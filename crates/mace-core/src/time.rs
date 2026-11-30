//! Time value types. Core never reads the wall clock or a monotonic clock
//! directly; implementations are supplied through the [`crate::traits`]
//! boundary traits (TD section 3).

use serde::{Deserialize, Serialize};
use std::time::Duration;

/// UTC wall-clock instant in whole seconds since the Unix epoch.
///
/// Wire encoding is RFC 3339 (TD section 12); this type is the internal
/// canonical form and conversions happen at the protocol boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Timestamp(pub i64);

impl Timestamp {
    pub const UNIX_EPOCH: Timestamp = Timestamp(0);

    pub fn checked_add(self, d: Duration) -> Option<Timestamp> {
        let secs = i64::try_from(d.as_secs()).ok()?;
        self.0.checked_add(secs).map(Timestamp)
    }

    pub fn elapsed_since(self, earlier: Timestamp) -> Option<Duration> {
        let secs = self.0.checked_sub(earlier.0)?;
        u64::try_from(secs).ok().map(Duration::from_secs)
    }

    /// Millisecond precision is not representable; callers needing sub-second
    /// deadlines must use [`MonoMillis`] via the monotonic clock boundary.
    pub fn duration_until(self, later: Timestamp) -> Option<Duration> {
        later.elapsed_since(self)
    }
}

/// Monotonic clock reading in milliseconds. Used for execution grants and
/// lease deadlines where wall-clock synchronization must not be assumed
/// (TD section 9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MonoMillis(pub u64);

impl MonoMillis {
    pub fn checked_add(self, d: Duration) -> Option<MonoMillis> {
        let ms = u64::try_from(d.as_millis()).ok()?;
        self.0.checked_add(ms).map(MonoMillis)
    }

    pub fn elapsed_since(self, earlier: MonoMillis) -> Option<Duration> {
        self.0.checked_sub(earlier.0).map(Duration::from_millis)
    }
}

/// Non-negative duration with an explicit unit on the wire (TD section 12).
/// Internally always [`Duration`]; serialization chooses the unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DurationMs(pub u64);

impl DurationMs {
    pub fn as_duration(self) -> Duration {
        Duration::from_millis(self.0)
    }
}
