//! Execution Host loop (v0.0.1 local scope).
//!
//! The Host owns a `SqliteStore`, accepts framed JSON-RPC connections on a
//! local endpoint, and dispatches through `authority::dispatch_with_clock`.
//! Remote transport and native binding integration are later milestones.

use crate::authority;
use crate::store::SqliteStore;
use mace_protocol::jsonrpc::JsonRpcError;
use mace_protocol::jsonrpc::JsonRpcRequest;
use serde_json::Value;
use std::io;
use std::path::Path;
use std::sync::Arc;

/// In-process host: serves IPC connections against a shared store.
pub struct Host {
    store: Arc<SqliteStore>,
}

impl Host {
    /// Opens (or creates) the authority store at `db_path` and revalidates
    /// marker leases against the monotonic clock (TD 9.4: restart requires
    /// lease revalidation, never inferred renewal).
    pub fn open(db_path: &Path) -> Result<Self, io::Error> {
        let store = SqliteStore::open(db_path).map_err(|e| io::Error::other(e.to_string()))?;
        authority::revalidate_marker_leases(&store, authority::system_clock())
            .map_err(|e| io::Error::other(e.to_string()))?;
        Ok(Self {
            store: Arc::new(store),
        })
    }

    /// In-memory store for tests and `mace dev` runs.
    pub fn in_memory() -> Result<Self, io::Error> {
        let store = SqliteStore::in_memory().map_err(|e| io::Error::other(e.to_string()))?;
        authority::revalidate_marker_leases(&store, authority::system_clock())
            .map_err(|e| io::Error::other(e.to_string()))?;
        Ok(Self {
            store: Arc::new(store),
        })
    }

    /// Request handler bound to this host's store; usable with
    /// `ipc::serve_connection` over any transport.
    pub fn handler(&self) -> impl FnMut(JsonRpcRequest) -> Result<Value, JsonRpcError> + '_ {
        let store = &self.store;
        move |req: JsonRpcRequest| {
            authority::dispatch_with_clock(store, &req, authority::system_clock())
        }
    }

    pub fn store(&self) -> &SqliteStore {
        &self.store
    }
}
