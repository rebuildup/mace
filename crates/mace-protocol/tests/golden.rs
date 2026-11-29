//! Golden contract tests: canonical serialization and digest stability.
//! Fixture files are the agreed wire bytes; changes require a contract
//! revision (M1-06 owns the full surface).

use mace_protocol::*;
use serde_json::Value;
use std::fs;
use std::path::Path;

fn fixture(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    fs::read_to_string(path).unwrap()
}

/// Decodes every complete JSONL frame in `text`.
fn decode_all(text: &str) -> Vec<Value> {
    let mut buf = text.as_bytes().to_vec();
    let mut out = Vec::new();
    while !buf.is_empty() {
        match decode_frame(&buf).unwrap() {
            Some((v, used)) => {
                buf.drain(..used);
                if !v.is_null() {
                    out.push(v);
                }
            }
            None => break,
        }
    }
    out
}

#[test]
fn session_hello_frames_decode() {
    let frames = decode_all(&fixture("session-hello.jsonl"));
    assert_eq!(frames.len(), 2);
    let req: JsonRpcRequest = serde_json::from_value(frames[0].clone()).unwrap();
    req.validate().unwrap();
    assert_eq!(req.method, "host.hello");
    assert_eq!(
        req.operation_id.unwrap().to_string(),
        "66666666-7777-4888-8999-000000000000"
    );
    let res: JsonRpcResponse = serde_json::from_value(frames[1].clone()).unwrap();
    assert!(res.error.is_none());
    assert!(res.result.is_some());
}

#[test]
fn delivery_submit_roundtrip() {
    let frames = decode_all(&fixture("delivery-submit.jsonl"));
    assert_eq!(frames.len(), 2);
    let req: JsonRpcRequest = serde_json::from_value(frames[0].clone()).unwrap();
    assert_eq!(req.method, "delivery.submit");
    let res: JsonRpcResponse = serde_json::from_value(frames[1].clone()).unwrap();
    let result = res.result.unwrap();
    assert_eq!(result["state"], "host_accepted");
    assert_eq!(result["replayed"], false);
}

#[test]
fn event_envelope_fixture_validates() {
    let text = fixture("event-envelope.json");
    let env: EventEnvelope = serde_json::from_str(&text).unwrap();
    env.validate_shape().unwrap();
    assert_eq!(env.seq, 7);
    assert_eq!(env.observed_at, "2026-11-29T12:00:00Z");
    // Re-serialization must be stable for digest-relevant fields.
    let again = serde_json::to_string(&env).unwrap();
    let env2: EventEnvelope = serde_json::from_str(&again).unwrap();
    assert_eq!(env, env2);
}

#[test]
fn digest_canonical_stability() {
    let payload = br#"{"finish":"stop","text":"OK"}"#;
    let d = content_digest(payload);
    assert!(d.starts_with("sha256:"));
    assert_eq!(d.len(), 71);
    assert!(d[7..].chars().all(|c| c.is_ascii_hexdigit()));
    assert!(verify_digest(&d, payload));
    assert!(!verify_digest(&d, b"different"));
}

#[test]
fn encode_frame_is_stable() {
    let v: Value = serde_json::from_str(&fixture("event-envelope.json")).unwrap();
    let f1 = encode_frame(&v).unwrap();
    let f2 = encode_frame(&v).unwrap();
    assert_eq!(f1, f2);
    assert!(f1.ends_with(b"\n"));
}
