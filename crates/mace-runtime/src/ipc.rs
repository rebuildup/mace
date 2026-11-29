//! Local IPC transport: line-delimited JSON-RPC frames (TD §12) over an
//! OS-named local socket (Windows named pipe / Unix domain socket).
//!
//! v0.0.1 scope is loopback-only; remote transport is v0.1.0 M2 scope.

use mace_protocol::codec::{MAX_FRAME_BYTES, decode_frame, encode_frame};
use mace_protocol::error::{ErrorCode, ProtocolError};
use mace_protocol::jsonrpc::{JsonRpcError, JsonRpcRequest, JsonRpcResponse};
use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};

/// Serves one connection: reads framed requests until EOF, dispatches to
/// `handler`, writes one framed response per request.
///
/// The handler returns `Ok(result)` for a success response or `Err(error)`
/// for a JSON-RPC error response; `ProtocolError` is reserved for frame
/// violations which terminate the connection.
pub fn serve_connection<R, W, F>(reader: R, writer: &mut W, mut handler: F) -> std::io::Result<()>
where
    R: Read,
    W: Write,
    F: FnMut(JsonRpcRequest) -> Result<Value, JsonRpcError>,
{
    let mut reader = BufReader::new(reader);
    loop {
        let line = match read_frame_line(&mut reader)? {
            Some(l) => l,
            None => return Ok(()),
        };
        match decode_frame(&line) {
            Ok(Some((Value::Null, _))) => continue, // blank line
            Ok(Some((value, _))) => {
                let request: JsonRpcRequest = match serde_json::from_value(value) {
                    Ok(r) => r,
                    Err(e) => {
                        write_raw_error(writer, ErrorCode::InvalidRequest, &e.to_string())?;
                        continue;
                    }
                };
                let response = match handler(request.clone()) {
                    Ok(result) => JsonRpcResponse::ok(request.id.clone(), result),
                    Err(err) => JsonRpcResponse {
                        jsonrpc: "2.0".into(),
                        id: request.id.clone(),
                        result: None,
                        error: Some(err),
                    },
                };
                write_value(
                    writer,
                    &serde_json::to_value(&response).unwrap_or(Value::Null),
                )?;
            }
            Ok(None) => continue,
            Err(e) => {
                write_raw_error(writer, ErrorCode::ParseError, &e.to_string())?;
                return Ok(());
            }
        }
    }
}

/// Reads one JSONL frame (LF or CRLF terminated) into a byte buffer.
/// Returns `Ok(None)` on EOF. Frames over `MAX_FRAME_BYTES` are rejected.
fn read_frame_line<R: BufRead>(reader: &mut R) -> std::io::Result<Option<Vec<u8>>> {
    let mut buf = Vec::new();
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            return if buf.is_empty() {
                Ok(None)
            } else {
                Ok(Some(buf))
            };
        }
        if let Some(pos) = available.iter().position(|b| *b == b'\n') {
            buf.extend_from_slice(&available[..=pos]);
            reader.consume(pos + 1);
            if buf.len() > MAX_FRAME_BYTES + 2 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    ProtocolError::FrameTooLarge { size: buf.len() }.to_string(),
                ));
            }
            return Ok(Some(buf));
        }
        buf.extend_from_slice(available);
        let len = available.len();
        reader.consume(len);
        if buf.len() > MAX_FRAME_BYTES + 2 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                ProtocolError::FrameTooLarge { size: buf.len() }.to_string(),
            ));
        }
    }
}

fn write_value<W: Write>(writer: &mut W, value: &Value) -> std::io::Result<()> {
    let frame = encode_frame(value)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))?;
    writer.write_all(&frame)?;
    writer.flush()
}

fn write_raw_error<W: Write>(
    writer: &mut W,
    code: ErrorCode,
    message: &str,
) -> std::io::Result<()> {
    let err = JsonRpcError::from_code(code, message.to_string());
    let value = serde_json::json!({
        "jsonrpc": "2.0",
        "id": null,
        "error": err,
    });
    write_value(writer, &value)
}

/// Blocking client call: sends one request frame, reads one response frame.
pub fn call<W: Write, R: Read>(
    writer: &mut W,
    reader: &mut BufReader<R>,
    request: &JsonRpcRequest,
) -> Result<JsonRpcResponse, ProtocolError> {
    let value =
        serde_json::to_value(request).map_err(|e| ProtocolError::MalformedFrame(e.to_string()))?;
    let frame = encode_frame(&value)?;
    writer
        .write_all(&frame)
        .and_then(|_| writer.flush())
        .map_err(|e| ProtocolError::MalformedFrame(e.to_string()))?;
    let line = read_frame_line(reader)
        .map_err(|e| ProtocolError::MalformedFrame(e.to_string()))?
        .ok_or_else(|| ProtocolError::MalformedFrame("connection closed".into()))?;
    match decode_frame(&line)? {
        Some((Value::Null, _)) => Err(ProtocolError::MalformedFrame("empty response frame".into())),
        Some((value, _)) => {
            serde_json::from_value(value).map_err(|e| ProtocolError::MalformedFrame(e.to_string()))
        }
        None => Err(ProtocolError::MalformedFrame(
            "incomplete response frame".into(),
        )),
    }
}
