//! Loopback TCP transport for the local Authority/Host endpoint.
//!
//! v0.0.1 scope is 127.0.0.1 only. The server binds an ephemeral port and
//! publishes `{port, pid, version, db_path}` as JSON to an endpoint file so
//! CLI clients can discover it without a fixed port.

use crate::host::Host;
use crate::ipc;
use mace_protocol::jsonrpc::JsonRpcRequest;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// Published endpoint descriptor.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EndpointInfo {
    pub port: u16,
    pub pid: u32,
    pub protocol_version: u32,
    pub host_version: String,
    #[serde(default)]
    pub db_path: Option<String>,
}

/// Default endpoint file location: `$MACE_STATE_DIR/authority.json`,
/// falling back to `<cwd>/.mace/authority.json`.
pub fn default_endpoint_path() -> PathBuf {
    if let Ok(dir) = std::env::var("MACE_STATE_DIR") {
        return Path::new(&dir).join("authority.json");
    }
    std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join(".mace")
        .join("authority.json")
}

/// Binds 127.0.0.1:0, writes the endpoint file, and serves connections
/// forever (one thread per connection). Returns the bound port.
pub fn serve(
    host: Arc<Host>,
    endpoint_path: &Path,
    db_path: Option<&Path>,
) -> std::io::Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    listener.set_nonblocking(false)?;

    if let Some(parent) = endpoint_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let info = EndpointInfo {
        port,
        pid: std::process::id(),
        protocol_version: mace_protocol::types::PROTOCOL_VERSION,
        host_version: env!("CARGO_PKG_VERSION").to_string(),
        db_path: db_path.map(|p| p.to_string_lossy().to_string()),
    };
    std::fs::write(endpoint_path, serde_json::to_vec_pretty(&info)?)?;

    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                let host = Arc::clone(&host);
                std::thread::spawn(move || {
                    let _ = serve_stream(stream, host);
                });
            }
            Err(e) => {
                eprintln!("accept error: {e}");
            }
        }
    }
    Ok(port)
}

fn serve_stream(stream: TcpStream, host: Arc<Host>) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    let handler = host.handler();
    let reader = stream.try_clone()?;
    let mut writer = stream;
    ipc::serve_connection(reader, &mut writer, handler)
}

/// Reads the endpoint file and connects. Returns a connected stream pair
/// (reader half wrapped by caller in BufReader).
pub fn connect(endpoint_path: &Path) -> Result<TcpStream, ConnectError> {
    let info = read_endpoint(endpoint_path)?;
    let addr = format!("127.0.0.1:{}", info.port);
    // Connect first: the pid probe shells out to `kill -0`, which sandboxed
    // agent shells can deny — a false "stale endpoint" while the authority
    // is healthy (#399). The TCP connect is the authoritative check; the
    // pid probe only classifies a refused connection as stale vs
    // unreachable.
    match TcpStream::connect(&addr) {
        Ok(stream) => {
            stream.set_nodelay(true)?;
            Ok(stream)
        }
        Err(e) => {
            // Stale requires positive evidence: a refused/failed connect
            // plus a pid probe that *ran* and reported the process dead.
            // Sandboxed agent shells can deny both the TCP connect and the
            // `kill -0` probe — reporting "stale endpoint" there is a false
            // positive while the authority is healthy (#438).
            if pid_state(info.pid) == Some(false) {
                return Err(ConnectError::StaleEndpoint(format!(
                    "endpoint pid {} is not running",
                    info.pid
                )));
            }
            Err(ConnectError::Unreachable(format!("{addr}: {e}")))
        }
    }
}

#[derive(Debug)]
pub enum ConnectError {
    Io(std::io::Error),
    StaleEndpoint(String),
    Unreachable(String),
}

impl std::fmt::Display for ConnectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConnectError::Io(e) => write!(f, "io: {e}"),
            ConnectError::StaleEndpoint(m) => write!(f, "stale endpoint: {m}"),
            ConnectError::Unreachable(m) => write!(f, "unreachable: {m}"),
        }
    }
}

impl std::error::Error for ConnectError {}

impl From<std::io::Error> for ConnectError {
    fn from(e: std::io::Error) -> Self {
        ConnectError::Io(e)
    }
}

fn read_endpoint(path: &Path) -> Result<EndpointInfo, ConnectError> {
    let bytes = std::fs::read(path)
        .map_err(|e| ConnectError::Unreachable(format!("cannot read {}: {e}", path.display())))?;
    serde_json::from_slice(&bytes)
        .map_err(|e| ConnectError::Unreachable(format!("bad endpoint file: {e}")))
}

/// Best-effort local process liveness probe used by endpoint validation
/// and launch reconciliation (#376).
pub fn pid_alive(pid: u32) -> bool {
    match pid_state(pid) {
        Some(alive) => alive,
        // unix probe spawn denied → dead (unchanged); platforms without a
        // probe stay advisory-alive.
        None => !cfg!(unix),
    }
}

/// Tri-state liveness probe: `Some(alive)` when the probe ran,
/// `None` when it could not (e.g. sandbox denies the `kill` spawn).
/// `connect` needs the distinction — an unavailable probe is not proof
/// of a dead endpoint (#438).
fn pid_state(pid: u32) -> Option<bool> {
    #[cfg(unix)]
    {
        // Linux: /proc needs no external binary (minimal containers may
        // lack procps, so `kill -0` is not reliable there).
        if Path::new("/proc").is_dir() {
            return Some(Path::new(&format!("/proc/{pid}")).exists());
        }
        // Other unixes (macOS): `kill -0` semantics via the kill binary.
        let rc = std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
        match rc {
            Ok(s) => Some(s.success()),
            Err(_) => None,
        }
    }
    #[cfg(windows)]
    {
        // OpenProcess probe is heavier than the TCP connect the caller
        // performs anyway; treat the pid check as advisory on Windows.
        let _ = pid;
        None
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = pid;
        None
    }
}

/// One blocking RPC round-trip over a fresh connection.
pub fn rpc(endpoint_path: &Path, request: &JsonRpcRequest) -> Result<Value, RpcError> {
    rpc_timeout(endpoint_path, request, Duration::from_secs(30))
}

/// One blocking RPC round-trip with an explicit read timeout. Long-poll
/// methods such as `delivery.await` need a timeout exceeding their server
/// side wait.
pub fn rpc_timeout(
    endpoint_path: &Path,
    request: &JsonRpcRequest,
    read_timeout: Duration,
) -> Result<Value, RpcError> {
    let stream = connect(endpoint_path).map_err(|e| RpcError::Connect(e.to_string()))?;
    stream
        .set_read_timeout(Some(read_timeout))
        .map_err(|e| RpcError::Io(e.to_string()))?;
    let mut reader = std::io::BufReader::new(
        stream
            .try_clone()
            .map_err(|e| RpcError::Io(e.to_string()))?,
    );
    let mut writer = stream;
    let response = ipc::call(&mut writer, &mut reader, request)
        .map_err(|e| RpcError::Protocol(e.to_string()))?;
    if let Some(err) = response.error {
        return Err(RpcError::Remote {
            code: err.code,
            mace_code: err.mace_code.map(|c| format!("{c:?}")),
            message: err.message,
        });
    }
    Ok(response.result.unwrap_or(Value::Null))
}

#[derive(Debug)]
pub enum RpcError {
    Connect(String),
    Io(String),
    Protocol(String),
    Remote {
        code: i64,
        mace_code: Option<String>,
        message: String,
    },
}

impl std::fmt::Display for RpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RpcError::Connect(m) => write!(f, "connect: {m}"),
            RpcError::Io(m) => write!(f, "io: {m}"),
            RpcError::Protocol(m) => write!(f, "protocol: {m}"),
            RpcError::Remote { code, message, .. } => write!(f, "remote {code}: {message}"),
        }
    }
}

impl std::error::Error for RpcError {}
