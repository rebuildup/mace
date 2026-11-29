//! System clock and ID generator boundary implementations.

use mace_core::time::{MonoMillis, Timestamp};
use mace_core::traits::{Clock, IdGenerator};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Wall + monotonic clock backed by the OS.
pub struct SystemClock {
    start_instant: std::time::Instant,
}

impl SystemClock {
    pub fn new() -> Self {
        Self {
            start_instant: std::time::Instant::now(),
        }
    }
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for SystemClock {
    fn now(&self) -> Timestamp {
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        Timestamp(secs)
    }

    fn mono_now(&self) -> MonoMillis {
        let ms = self.start_instant.elapsed().as_millis() as u64;
        MonoMillis(ms)
    }
}

/// UUID v4 identifier generator.
pub struct SystemIds;

impl IdGenerator for SystemIds {
    fn next_uuid(&self) -> uuid::Uuid {
        uuid::Uuid::new_v4()
    }
}

/// Deterministic ID generator for tests: sequential UUIDs from a counter.
pub struct SeqIds(pub AtomicU64);

impl SeqIds {
    pub fn new(start: u64) -> Self {
        Self(AtomicU64::new(start))
    }
}

impl IdGenerator for SeqIds {
    fn next_uuid(&self) -> uuid::Uuid {
        let n = self.0.fetch_add(1, Ordering::SeqCst);
        uuid::Uuid::from_u128(n as u128)
    }
}
