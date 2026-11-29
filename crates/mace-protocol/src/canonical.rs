//! Canonical encodings required by TD section 12.

use sha2::{Digest, Sha256};

/// Computes `sha256:` + 64 lowercase hex over the given canonical bytes.
pub fn content_digest(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    let out = h.finalize();
    let mut s = String::with_capacity(7 + 64);
    s.push_str("sha256:");
    for b in out {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

/// Verifies a `sha256:<64 lowercase hex>` digest string against bytes.
pub fn verify_digest(digest: &str, bytes: &[u8]) -> bool {
    digest.len() == 71
        && digest.starts_with("sha256:")
        && digest[7..]
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        && content_digest(bytes) == digest
}

/// RFC 3339 UTC timestamp used on the wire. `time` crate handles the
/// calendar rules; we pin the format to seconds precision with `Z`.
pub fn format_timestamp(secs: i64) -> String {
    use time::OffsetDateTime;
    use time::format_description::well_known::Rfc3339;
    OffsetDateTime::from_unix_timestamp(secs)
        .map(|t| {
            // Rfc3339 may emit "+00:00"; normalize to "Z" per canonical form.
            let s = t.format(&Rfc3339).unwrap_or_default();
            s.strip_suffix("+00:00")
                .map(|p| format!("{p}Z"))
                .unwrap_or(s)
        })
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".to_string())
}

/// Parses an RFC 3339 timestamp to unix seconds. Accepts `Z` and numeric
/// offsets; rejects anything else.
pub fn parse_timestamp(s: &str) -> Option<i64> {
    use time::OffsetDateTime;
    use time::format_description::well_known::Rfc3339;
    OffsetDateTime::parse(s, &Rfc3339)
        .ok()
        .map(|t| t.unix_timestamp())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digest_format() {
        let d = content_digest(b"mace");
        assert!(d.starts_with("sha256:"));
        assert_eq!(d.len(), 71);
        assert!(verify_digest(&d, b"mace"));
        assert!(!verify_digest(&d, b"other"));
        assert!(!verify_digest("sha256:XYZ", b"mace"));
        assert!(!verify_digest(&d.to_uppercase(), b"mace"));
    }

    #[test]
    fn timestamp_roundtrip() {
        let s = format_timestamp(1_700_000_000);
        assert!(s.ends_with('Z'));
        assert_eq!(parse_timestamp(&s), Some(1_700_000_000));
        assert_eq!(parse_timestamp("not-a-time"), None);
    }
}
