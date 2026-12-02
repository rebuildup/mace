//! Simulated transport boundary for the Authority/Host wire (TD §12, §23).
//!
//! [`InMemoryTransport`] is a deterministic in-process `HostTransport` pair
//! used by contract and fault tests; [`FaultTransport`] layers scripted
//! frame faults (drop / corrupt / duplicate / break) over any
//! `HostTransport`. [`WirePeer`] is the bidirectional JSON-RPC endpoint:
//! either side may originate requests and notifications while a call is
//! in flight (TD 5.5 invocation flow, §12 "HostはAuthority応答待ちで他の
//! 通信処理をブロックしない").

use mace_core::traits::{HostTransport, TransportError};
use mace_protocol::codec::{MAX_FRAME_BYTES, decode_frame, encode_frame};
use mace_protocol::jsonrpc::{JsonRpcError, JsonRpcNotification, JsonRpcRequest, JsonRpcResponse};
use serde_json::Value;
use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex};

// ---------- in-memory transport ----------

struct Shared {
    /// Frames queued for the `a` end (sent by `b`).
    to_a: VecDeque<Vec<u8>>,
    /// Frames queued for the `b` end (sent by `a`).
    to_b: VecDeque<Vec<u8>>,
    closed: bool,
}

/// One end of an in-memory `HostTransport` pair. `recv` blocks until a
/// frame arrives or the peer closes the connection.
pub struct InMemoryTransport {
    shared: Arc<(Mutex<Shared>, Condvar)>,
    /// `true` for the `a` end (sends into `to_b`), `false` for `b`.
    is_a: bool,
}

/// Creates a connected pair `(a, b)` sharing one queue set.
pub fn in_memory_pair() -> (InMemoryTransport, InMemoryTransport) {
    let shared = Arc::new((
        Mutex::new(Shared {
            to_a: VecDeque::new(),
            to_b: VecDeque::new(),
            closed: false,
        }),
        Condvar::new(),
    ));
    (
        InMemoryTransport {
            shared: Arc::clone(&shared),
            is_a: true,
        },
        InMemoryTransport {
            shared,
            is_a: false,
        },
    )
}

impl InMemoryTransport {
    /// Orderly close: queued frames remain receivable, then `recv`
    /// returns `Ok(None)` (stream end).
    pub fn close(&self) {
        let (lock, cv) = &*self.shared;
        lock.lock().unwrap().closed = true;
        cv.notify_all();
    }

    /// Non-blocking receive for tests: pops the next queued frame, or
    /// `Ok(None)` when the queue is empty or the stream ended.
    pub fn try_recv(&self) -> Result<Option<Vec<u8>>, TransportError> {
        let (lock, _) = &*self.shared;
        let mut s = lock.lock().unwrap();
        let q = if self.is_a { &mut s.to_a } else { &mut s.to_b };
        Ok(q.pop_front())
    }
}

impl HostTransport for InMemoryTransport {
    fn send(&mut self, frame: &[u8]) -> Result<(), TransportError> {
        if frame.len() > MAX_FRAME_BYTES + 2 {
            return Err(TransportError::FrameTooLarge);
        }
        let (lock, cv) = &*self.shared;
        let mut s = lock.lock().unwrap();
        if s.closed {
            return Err(TransportError::Closed);
        }
        let q = if self.is_a { &mut s.to_b } else { &mut s.to_a };
        q.push_back(frame.to_vec());
        cv.notify_all();
        Ok(())
    }

    fn recv(&mut self) -> Result<Option<Vec<u8>>, TransportError> {
        let (lock, cv) = &*self.shared;
        let mut s = lock.lock().unwrap();
        loop {
            let q = if self.is_a { &mut s.to_a } else { &mut s.to_b };
            if let Some(f) = q.pop_front() {
                return Ok(Some(f));
            }
            if s.closed {
                return Ok(None);
            }
            s = cv.wait(s).unwrap();
        }
    }
}

// ---------- fault injection ----------

/// One scripted transport fault (TD §23 simulated failpoints).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaultStep {
    /// The frame is accepted but never delivered (ACK-loss style, F-07).
    Drop,
    /// The next received frame is delivered twice.
    Duplicate,
    /// The next received frame's bytes are corrupted in flight.
    Corrupt,
    /// The connection breaks: every later send/recv fails. Persistent.
    Break,
}

/// `HostTransport` decorator that consumes armed fault steps in order,
/// once each, on the matching direction. Arming is deterministic: tests
/// script exactly which frame is affected.
pub struct FaultTransport<T: HostTransport> {
    inner: T,
    send_faults: VecDeque<FaultStep>,
    recv_faults: VecDeque<FaultStep>,
    /// Set once `Break` fires; the transport stays broken.
    broken: bool,
    /// Frame held by an armed `Duplicate` step, returned once more.
    duplicated: Option<Vec<u8>>,
}

impl<T: HostTransport> FaultTransport<T> {
    pub fn new(inner: T) -> Self {
        Self {
            inner,
            send_faults: VecDeque::new(),
            recv_faults: VecDeque::new(),
            broken: false,
            duplicated: None,
        }
    }

    /// Arms faults applied to subsequent `send` calls, in order.
    pub fn arm_send(&mut self, steps: impl IntoIterator<Item = FaultStep>) {
        self.send_faults.extend(steps);
    }

    /// Arms faults applied to subsequent `recv` calls, in order.
    pub fn arm_recv(&mut self, steps: impl IntoIterator<Item = FaultStep>) {
        self.recv_faults.extend(steps);
    }

    pub fn inner(&self) -> &T {
        &self.inner
    }

    pub fn inner_mut(&mut self) -> &mut T {
        &mut self.inner
    }

    fn take_send_fault(&mut self) -> Option<FaultStep> {
        self.send_faults.pop_front()
    }

    fn take_recv_fault(&mut self) -> Option<FaultStep> {
        self.recv_faults.pop_front()
    }

    /// Applies a received-frame mutation for `Corrupt`: breaks the JSON
    /// envelope's second byte (the opening quote of `"jsonrpc"`) so the
    /// peer's decode deterministically fails.
    fn corrupt(frame: &mut [u8]) {
        if frame.len() > 2 {
            frame[1] = 0xFF;
        }
    }
}

impl<T: HostTransport> HostTransport for FaultTransport<T> {
    fn send(&mut self, frame: &[u8]) -> Result<(), TransportError> {
        if self.broken {
            return Err(TransportError::Io(
                "injected fault: connection broken".into(),
            ));
        }
        match self.take_send_fault() {
            Some(FaultStep::Drop) => Ok(()),
            Some(FaultStep::Break) => {
                self.broken = true;
                Err(TransportError::Io(
                    "injected fault: connection broken".into(),
                ))
            }
            Some(FaultStep::Duplicate) | Some(FaultStep::Corrupt) => {
                // Not meaningful on send; deliver unchanged and consume.
                self.inner.send(frame)
            }
            None => self.inner.send(frame),
        }
    }

    fn recv(&mut self) -> Result<Option<Vec<u8>>, TransportError> {
        if self.broken {
            return Err(TransportError::Io(
                "injected fault: connection broken".into(),
            ));
        }
        if let Some(frame) = self.duplicated.take() {
            // A `Duplicate` step was consumed earlier: replay it once,
            // then fall through so the next real frame is also fetched
            // only after the replay is drained.
            return Ok(Some(frame));
        }
        match self.take_recv_fault() {
            Some(FaultStep::Drop) => {
                // Discard the next inbound frame entirely.
                match self.inner.recv()? {
                    Some(_) => Ok(self.recv()?),
                    None => Ok(None),
                }
            }
            Some(FaultStep::Duplicate) => {
                let frame = self.inner.recv()?;
                if let Some(f) = &frame {
                    self.duplicated = Some(f.clone());
                }
                Ok(frame)
            }
            Some(FaultStep::Corrupt) => match self.inner.recv()? {
                Some(mut f) => {
                    Self::corrupt(&mut f);
                    Ok(Some(f))
                }
                None => Ok(None),
            },
            Some(FaultStep::Break) => {
                self.broken = true;
                Err(TransportError::Io(
                    "injected fault: connection broken".into(),
                ))
            }
            None => self.inner.recv(),
        }
    }
}

// ---------- bidirectional wire peer ----------

/// One inbound wire message, classified by envelope shape.
#[derive(Debug)]
pub enum PeerEvent {
    /// Response correlated to an outstanding request id.
    Response(JsonRpcResponse),
    /// Peer-initiated request expecting a response.
    Request(JsonRpcRequest),
    /// Peer-initiated notification (no response).
    Notification(JsonRpcNotification),
}

/// Errors surfaced by [`WirePeer`].
#[derive(Debug)]
pub enum PeerError {
    /// Orderly stream end while awaiting a message.
    Closed,
    /// Frame could not be decoded or did not match any envelope shape.
    Malformed(String),
    /// Transport-level failure.
    Transport(TransportError),
}

impl std::fmt::Display for PeerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PeerError::Closed => write!(f, "connection closed"),
            PeerError::Malformed(m) => write!(f, "malformed frame: {m}"),
            PeerError::Transport(e) => write!(f, "transport: {e}"),
        }
    }
}

impl std::error::Error for PeerError {}

impl From<TransportError> for PeerError {
    fn from(e: TransportError) -> Self {
        PeerError::Transport(e)
    }
}

/// Bidirectional JSON-RPC endpoint over a `HostTransport` (TD §12).
///
/// `call` sends a request and reads frames until the matching response
/// arrives; requests and notifications received while waiting are queued
/// in `inbox` and surfaced by [`WirePeer::next_event`], so a caller can
/// service peer-initiated RPCs without blocking its own calls (TD 12:
/// the host must not stall other traffic while awaiting a response).
pub struct WirePeer<T: HostTransport> {
    transport: T,
    inbox: VecDeque<PeerEvent>,
}

impl<T: HostTransport> WirePeer<T> {
    pub fn new(transport: T) -> Self {
        Self {
            transport,
            inbox: VecDeque::new(),
        }
    }

    pub fn transport(&self) -> &T {
        &self.transport
    }

    pub fn transport_mut(&mut self) -> &mut T {
        &mut self.transport
    }

    fn write_value(&mut self, value: &Value) -> Result<(), PeerError> {
        let frame = encode_frame(value).map_err(|e| PeerError::Malformed(e.to_string()))?;
        self.transport.send(&frame).map_err(PeerError::Transport)
    }

    pub fn send_request(&mut self, req: &JsonRpcRequest) -> Result<(), PeerError> {
        let value = serde_json::to_value(req).map_err(|e| PeerError::Malformed(e.to_string()))?;
        self.write_value(&value)
    }

    pub fn send_response(&mut self, resp: &JsonRpcResponse) -> Result<(), PeerError> {
        let value = serde_json::to_value(resp).map_err(|e| PeerError::Malformed(e.to_string()))?;
        self.write_value(&value)
    }

    pub fn send_notification(&mut self, n: &JsonRpcNotification) -> Result<(), PeerError> {
        let value = serde_json::to_value(n).map_err(|e| PeerError::Malformed(e.to_string()))?;
        self.write_value(&value)
    }

    /// Next inbound event: queued inbox first, then the transport.
    /// `Ok(None)` means orderly stream end.
    pub fn next_event(&mut self) -> Result<Option<PeerEvent>, PeerError> {
        if let Some(e) = self.inbox.pop_front() {
            return Ok(Some(e));
        }
        self.recv_event()
    }

    /// Reads exactly one frame from the transport and classifies it.
    fn recv_event(&mut self) -> Result<Option<PeerEvent>, PeerError> {
        let Some(bytes) = self.transport.recv()? else {
            return Ok(None);
        };
        classify_frame(&bytes).map(Some)
    }

    /// Sends `req`, then reads transport frames until the response with
    /// the matching id arrives. Non-matching inbound events are queued
    /// for [`WirePeer::next_event`]. Returns `PeerError::Closed` on
    /// orderly stream end before the response.
    pub fn call(&mut self, req: &JsonRpcRequest) -> Result<JsonRpcResponse, PeerError> {
        self.send_request(req)?;
        loop {
            match self.recv_event()? {
                None => return Err(PeerError::Closed),
                Some(PeerEvent::Response(resp)) if resp.id == req.id => return Ok(resp),
                Some(e) => self.inbox.push_back(e),
            }
        }
    }

    /// Server-side helper: reads the next inbound event, dispatching
    /// requests through `handler` and writing the response back.
    /// Returns `Ok(false)` on orderly stream end.
    pub fn serve_next<F>(&mut self, mut handler: F) -> Result<bool, PeerError>
    where
        F: FnMut(&JsonRpcRequest) -> Result<Value, JsonRpcError>,
    {
        match self.next_event()? {
            None => Ok(false),
            Some(PeerEvent::Response(resp)) => {
                self.inbox.push_back(PeerEvent::Response(resp));
                Ok(true)
            }
            Some(PeerEvent::Notification(n)) => {
                let _ = n;
                Ok(true)
            }
            Some(PeerEvent::Request(req)) => {
                let response = match handler(&req) {
                    Ok(result) => JsonRpcResponse::ok(req.id.clone(), result),
                    Err(err) => JsonRpcResponse {
                        jsonrpc: "2.0".into(),
                        id: req.id.clone(),
                        result: None,
                        error: Some(err),
                    },
                };
                self.send_response(&response)?;
                Ok(true)
            }
        }
    }
}

/// Classifies one raw frame into a peer event. Frames that are neither a
/// valid response nor a request/notification envelope are rejected.
fn classify_frame(bytes: &[u8]) -> Result<PeerEvent, PeerError> {
    let malformed = |m: String| PeerError::Malformed(m);
    let (value, _) = decode_frame(bytes)
        .map_err(|e| malformed(e.to_string()))?
        .ok_or_else(|| malformed("incomplete frame".into()))?;
    if value.is_null() {
        return Err(malformed("empty frame".into()));
    }
    let has_method = value.get("method").is_some();
    let has_id = value.get("id").is_some();
    let has_result_or_error = value.get("result").is_some() || value.get("error").is_some();
    if has_id && has_result_or_error && !has_method {
        serde_json::from_value::<JsonRpcResponse>(value)
            .map(PeerEvent::Response)
            .map_err(|e| malformed(e.to_string()))
    } else if has_method {
        if has_id {
            serde_json::from_value::<JsonRpcRequest>(value)
                .map(PeerEvent::Request)
                .map_err(|e| malformed(e.to_string()))
        } else {
            serde_json::from_value::<JsonRpcNotification>(value)
                .map(PeerEvent::Notification)
                .map_err(|e| malformed(e.to_string()))
        }
    } else {
        Err(malformed(
            "frame has neither method nor result/error".into(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mace_protocol::error::ErrorCode;

    fn pair() -> (WirePeer<InMemoryTransport>, WirePeer<InMemoryTransport>) {
        let (a, b) = in_memory_pair();
        (WirePeer::new(a), WirePeer::new(b))
    }

    #[test]
    fn in_memory_roundtrip_request_response() {
        let (mut a, mut b) = pair();
        let server = std::thread::spawn(move || {
            while let Ok(Some(PeerEvent::Request(req))) = b.next_event() {
                b.send_response(&JsonRpcResponse::ok(
                    req.id.clone(),
                    serde_json::json!({"echo": req.method}),
                ))
                .unwrap();
            }
        });
        let req = JsonRpcRequest::new("test.ping", serde_json::json!({}));
        let resp = a.call(&req).unwrap();
        assert_eq!(resp.result.unwrap()["echo"], "test.ping");
        a.transport_mut().close();
        server.join().unwrap();
    }

    #[test]
    fn bidirectional_request_queued_while_call_in_flight() {
        let (mut a, mut b) = pair();
        let a_thread = std::thread::spawn(move || {
            let req = JsonRpcRequest::new("a.call", serde_json::json!({}));
            let resp = a.call(&req).unwrap();
            assert_eq!(resp.result.unwrap()["ok"], true);
            // The peer-initiated request sent mid-call must surface here.
            match a.next_event().unwrap() {
                Some(PeerEvent::Request(req)) => {
                    assert_eq!(req.method, "b.push");
                    a.send_response(&JsonRpcResponse::ok(
                        req.id.clone(),
                        serde_json::json!({"got": true}),
                    ))
                    .unwrap();
                }
                other => panic!("expected queued request, got {other:?}"),
            }
        });
        // B receives A's request, pushes its own request before replying.
        match b.next_event().unwrap() {
            Some(PeerEvent::Request(req)) => {
                let push = JsonRpcRequest::new("b.push", serde_json::json!({}));
                b.send_request(&push).unwrap();
                b.send_response(&JsonRpcResponse::ok(
                    req.id.clone(),
                    serde_json::json!({"ok": true}),
                ))
                .unwrap();
            }
            other => panic!("expected request, got {other:?}"),
        }
        a_thread.join().unwrap();
    }

    #[test]
    fn notification_has_no_response() {
        let (mut a, mut b) = pair();
        b.send_notification(&JsonRpcNotification::new(
            "events.available",
            serde_json::json!({"stream_id": "s1", "latest_seq": 3}),
        ))
        .unwrap();
        match a.next_event().unwrap() {
            Some(PeerEvent::Notification(n)) => assert_eq!(n.method, "events.available"),
            other => panic!("expected notification, got {other:?}"),
        }
    }

    #[test]
    fn serve_next_dispatches_request_and_writes_response() {
        let (mut a, mut b) = pair();
        let req = JsonRpcRequest::new("admin.marker.get", serde_json::json!({"marker_id": "m"}));
        let expected_id = req.id.clone();
        a.send_request(&req).unwrap();
        let served = b
            .serve_next(|r| {
                assert_eq!(r.method, "admin.marker.get");
                Ok(serde_json::json!({"found": true}))
            })
            .unwrap();
        assert!(served);
        match a.next_event().unwrap() {
            Some(PeerEvent::Response(resp)) => {
                assert_eq!(resp.id, expected_id);
                assert_eq!(resp.result.unwrap()["found"], true);
            }
            other => panic!("expected response, got {other:?}"),
        }
    }

    #[test]
    fn serve_next_writes_error_response() {
        let (mut a, mut b) = pair();
        let req = JsonRpcRequest::new("bad.method", serde_json::json!({}));
        let expected_id = req.id.clone();
        a.send_request(&req).unwrap();
        b.serve_next(|_| Err(JsonRpcError::from_code(ErrorCode::MethodNotFound, "nope")))
            .unwrap();
        match a.next_event().unwrap() {
            Some(PeerEvent::Response(resp)) => {
                assert_eq!(resp.id, expected_id);
                assert!(resp.error.is_some());
            }
            other => panic!("expected response, got {other:?}"),
        }
    }

    #[test]
    fn fault_drop_send_silently_discards_frame() {
        let (ta, tb) = in_memory_pair();
        let mut a = FaultTransport::new(ta);
        let mut b = WirePeer::new(tb);
        a.arm_send([FaultStep::Drop]);
        let req = JsonRpcRequest::new("x.y", serde_json::json!({}));
        let frame = encode_frame(&serde_json::to_value(&req).unwrap()).unwrap();
        a.send(&frame).unwrap();
        // The fault consumed the frame: nothing is queued for b, and a
        // second (unarmed) send arrives normally.
        assert!(matches!(b.transport_mut().try_recv(), Ok(None)));
        a.send(&frame).unwrap();
        assert!(b.transport_mut().try_recv().unwrap().is_some());
    }

    #[test]
    fn fault_corrupt_recv_breaks_decode() {
        let (ta, tb) = in_memory_pair();
        let mut a = WirePeer::new(ta);
        let mut b = FaultTransport::new(tb);
        let req = JsonRpcRequest::new("x.y", serde_json::json!({}));
        a.send_request(&req).unwrap();
        b.arm_recv([FaultStep::Corrupt]);
        let mut bp = WirePeer::new(b);
        let err = bp.next_event().unwrap_err();
        assert!(matches!(err, PeerError::Malformed(_)));
    }

    #[test]
    fn fault_duplicate_recv_delivers_frame_twice() {
        let (ta, tb) = in_memory_pair();
        let mut a = WirePeer::new(ta);
        let mut b = WirePeer::new(FaultTransport::new(tb));
        let n = JsonRpcNotification::new("events.available", serde_json::json!({}));
        a.send_notification(&n).unwrap();
        b.transport_mut().arm_recv([FaultStep::Duplicate]);
        let first = b.next_event().unwrap().unwrap();
        let second = b.next_event().unwrap().unwrap();
        assert!(matches!(first, PeerEvent::Notification(_)));
        assert!(matches!(second, PeerEvent::Notification(_)));
    }

    #[test]
    fn fault_break_persists_after_firing() {
        let (ta, _tb) = in_memory_pair();
        let mut a = FaultTransport::new(ta);
        a.arm_send([FaultStep::Break]);
        a.arm_recv([FaultStep::Break]);
        let frame = encode_frame(&serde_json::json!({"a": 1})).unwrap();
        assert!(a.send(&frame).is_err());
        // Once broken, every later operation fails without consuming
        // further armed steps.
        assert!(a.send(&frame).is_err());
        assert!(a.recv().is_err());
    }

    #[test]
    fn recv_returns_none_on_orderly_close() {
        let (ta, tb) = in_memory_pair();
        let mut a = WirePeer::new(ta);
        let mut b = WirePeer::new(tb);
        b.transport_mut().close();
        assert!(a.next_event().unwrap().is_none());
    }

    #[test]
    fn oversized_frame_rejected_on_send() {
        let (ta, _tb) = in_memory_pair();
        let mut t = ta;
        let big = vec![b'x'; MAX_FRAME_BYTES + 8];
        assert_eq!(t.send(&big), Err(TransportError::FrameTooLarge));
    }
}
