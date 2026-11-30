//! JSONL frame codec (TD section 12): UTF-8, one message per line, LF
//! standard, CRLF tolerated, no batching, 1 MiB maximum frame.

use crate::error::ProtocolError;
use serde_json::Value;

/// Maximum frame size: 1 MiB (TD section 12).
pub const MAX_FRAME_BYTES: usize = 1024 * 1024;

/// Encodes a JSON value as a single JSONL frame (compact JSON + LF).
pub fn encode_frame(value: &Value) -> Result<Vec<u8>, ProtocolError> {
    let mut bytes =
        serde_json::to_vec(value).map_err(|e| ProtocolError::MalformedFrame(e.to_string()))?;
    if bytes.len() > MAX_FRAME_BYTES {
        return Err(ProtocolError::FrameTooLarge { size: bytes.len() });
    }
    bytes.push(b'\n');
    Ok(bytes)
}

/// Decodes one JSONL frame from a byte buffer, returning the parsed value and
/// the number of bytes consumed (including the line terminator).
///
/// Accepts LF and CRLF terminators. Rejects frames over [`MAX_FRAME_BYTES`],
/// invalid UTF-8, trailing content on the line, and JSON arrays/batches.
pub fn decode_frame(buf: &[u8]) -> Result<Option<(Value, usize)>, ProtocolError> {
    // Find the line terminator.
    let mut end = None;
    let mut i = 0;
    while i < buf.len() {
        if buf[i] == b'\n' {
            end = Some(i);
            break;
        }
        i += 1;
    }
    let Some(nl) = end else {
        // No complete line yet. If the buffered partial line already exceeds
        // the limit we can fail fast; otherwise wait for more data.
        if buf.len() > MAX_FRAME_BYTES {
            return Err(ProtocolError::FrameTooLarge { size: buf.len() });
        }
        return Ok(None);
    };

    let mut line_end = nl;
    if line_end > 0 && buf[line_end - 1] == b'\r' {
        line_end -= 1;
    }
    let line = &buf[..line_end];
    if line.len() > MAX_FRAME_BYTES {
        return Err(ProtocolError::FrameTooLarge { size: line.len() });
    }
    if line.iter().all(|b| b.is_ascii_whitespace()) {
        // Empty lines carry no message; skip them.
        return Ok(Some((Value::Null, nl + 1)));
    }
    let text =
        std::str::from_utf8(line).map_err(|e| ProtocolError::MalformedFrame(e.to_string()))?;
    let value: Value =
        serde_json::from_str(text).map_err(|e| ProtocolError::MalformedFrame(e.to_string()))?;
    // Batches are forbidden (TD section 12).
    if value.is_array() {
        return Err(ProtocolError::MalformedFrame(
            "batch arrays are forbidden".into(),
        ));
    }
    Ok(Some((value, nl + 1)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn roundtrip_lf_and_crlf() {
        let v = json!({"jsonrpc":"2.0","id":"x","method":"m"});
        let frame = encode_frame(&v).unwrap();
        assert_eq!(frame.last(), Some(&b'\n'));
        let (back, used) = decode_frame(&frame).unwrap().unwrap();
        assert_eq!(used, frame.len());
        assert_eq!(back["method"], "m");

        let mut crlf = frame.clone();
        crlf.insert(crlf.len() - 1, b'\r');
        let (back2, _) = decode_frame(&crlf).unwrap().unwrap();
        assert_eq!(back2["method"], "m");
    }

    #[test]
    fn incomplete_frame_waits() {
        let v = json!({"a":1});
        let frame = encode_frame(&v).unwrap();
        let partial = &frame[..frame.len() - 1];
        assert!(decode_frame(partial).unwrap().is_none());
    }

    #[test]
    fn oversized_frame_rejected() {
        let big = json!({"data": "x".repeat(MAX_FRAME_BYTES)});
        assert!(matches!(
            encode_frame(&big),
            Err(ProtocolError::FrameTooLarge { .. })
        ));
    }

    #[test]
    fn batch_rejected() {
        let batch = json!([{"a":1},{"a":2}]);
        let frame = encode_frame(&batch).unwrap();
        assert!(decode_frame(&frame).is_err());
    }
}
