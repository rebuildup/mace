//! mace-core: pure domain model, state machines and boundary traits.
//!
//! No SQLite, OS, SSH, ACP or network dependencies (TD section 3, NFR-01).
//! Time and identifiers enter only through the [`traits`] boundary.

#![forbid(unsafe_code)]

pub mod delivery;
pub mod execution;
pub mod governance;
pub mod ids;
pub mod invariant;
pub mod marker;
pub mod time;
pub mod traits;
pub mod transfer;
pub mod types;

pub use governance::advisory;
pub use ids::*;
pub use time::{DurationMs, MonoMillis, Timestamp};
pub use traits::{CapabilityProfile, CapabilityStatus, Clock, IdGenerator};
pub use types::*;
