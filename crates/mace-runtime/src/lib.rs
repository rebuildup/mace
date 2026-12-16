//! mace-runtime: Authority store (SQLite), local IPC transport and host loop.
//!
//! Scope for v0.0.1: single-machine Authority + Execution Host over local
//! sockets. SSH/remote transport is v0.1.0 M2 scope (ADR-0007).

#![forbid(unsafe_code)]

pub mod advisory;
pub mod authority;
pub mod clock;
pub mod host;
pub mod ipc;
pub mod net;
pub mod store;
pub mod transport;

pub use clock::{SystemClock, SystemIds};
pub use store::SqliteStore;
