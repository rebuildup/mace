//! SQLite-backed authoritative store (TD section 17).
//!
//! Pragmas: foreign_keys=ON, WAL, synchronous=FULL. Migrations are
//! versioned; an incompatible database is never silently reinitialized.
//! Marker state is aggregated into a single row per marker; every mutation
//! is a CAS on (revision, generation) with the audit record in the same
//! transaction (INV-11).

use mace_core::delivery::{Delivery, DeliveryEvent, apply_delivery};
use mace_core::governance::VerificationPolicy;
use mace_core::ids::*;
use mace_core::time::Timestamp;
use mace_core::traits::{AuthorityStore, StoreError, TransitionRecord};
use mace_core::types::*;
use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;
use std::str::FromStr;
use std::sync::Mutex;

const SCHEMA_VERSION: i64 = 5;

const MIGRATIONS: &[&str] = &[
    // v1: initial schema
    "
    CREATE TABLE IF NOT EXISTS schema_meta (
        version INTEGER NOT NULL
    );
    INSERT OR IGNORE INTO schema_meta (version) VALUES (0);

    CREATE TABLE IF NOT EXISTS markers (
        marker_id TEXT PRIMARY KEY,
        objective_anchor TEXT NOT NULL,
        policy_ref TEXT NOT NULL,
        status TEXT NOT NULL,
        current_generation INTEGER NOT NULL,
        bearer_execution_id TEXT,
        current_term_id TEXT,
        term_seq INTEGER NOT NULL,
        consecutive_terms INTEGER NOT NULL,
        lease_state TEXT NOT NULL,
        term_budget TEXT NOT NULL,
        active_transfer_id TEXT,
        committed_transfer_id TEXT,
        revision INTEGER NOT NULL,
        record TEXT NOT NULL
    );

    CREATE TABLE IF NOT EXISTS participants (
        participant_id TEXT PRIMARY KEY,
        record TEXT NOT NULL
    );

    CREATE TABLE IF NOT EXISTS targets (
        target_id TEXT PRIMARY KEY,
        identity_fingerprint TEXT NOT NULL,
        record TEXT NOT NULL
    );

    CREATE TABLE IF NOT EXISTS executions (
        execution_id TEXT PRIMARY KEY,
        marker_id TEXT NOT NULL,
        participant_id TEXT NOT NULL,
        target_id TEXT NOT NULL,
        record TEXT NOT NULL
    );

    CREATE TABLE IF NOT EXISTS execution_grants (
        grant_id TEXT PRIMARY KEY,
        execution_id TEXT NOT NULL,
        grant_seq INTEGER NOT NULL,
        record TEXT NOT NULL,
        UNIQUE (execution_id, grant_seq)
    );

    CREATE TABLE IF NOT EXISTS session_bindings (
        binding_id TEXT PRIMARY KEY,
        session_namespace TEXT NOT NULL,
        session_ref TEXT NOT NULL,
        execution_id TEXT NOT NULL,
        released_at TEXT,
        created_at TEXT NOT NULL
    );
    -- Session exclusivity: at most one unreleased binding per
    -- (namespace, session_ref) (TD section 17).
    CREATE UNIQUE INDEX IF NOT EXISTS session_bindings_active
        ON session_bindings (session_namespace, session_ref)
        WHERE released_at IS NULL;

    CREATE TABLE IF NOT EXISTS mailbox_entries (
        message_id TEXT PRIMARY KEY,
        marker_id TEXT NOT NULL,
        mailbox_sequence INTEGER NOT NULL,
        record TEXT NOT NULL,
        UNIQUE (marker_id, mailbox_sequence)
    );

    CREATE TABLE IF NOT EXISTS deliveries (
        delivery_id TEXT PRIMARY KEY,
        marker_id TEXT NOT NULL,
        operation_id TEXT,
        payload_digest TEXT NOT NULL,
        record TEXT NOT NULL,
        UNIQUE (operation_id)
    );

    CREATE TABLE IF NOT EXISTS event_streams (
        stream_id TEXT PRIMARY KEY,
        kind TEXT NOT NULL,
        execution_id TEXT,
        marker_id TEXT,
        latest_seq INTEGER NOT NULL DEFAULT 0
    );

    CREATE TABLE IF NOT EXISTS events (
        stream_id TEXT NOT NULL,
        seq INTEGER NOT NULL,
        event_id TEXT NOT NULL,
        record TEXT NOT NULL,
        PRIMARY KEY (stream_id, seq),
        UNIQUE (stream_id, event_id)
    );

    CREATE TABLE IF NOT EXISTS stream_acks (
        stream_id TEXT PRIMARY KEY,
        last_contiguous_seq INTEGER NOT NULL
    );

    CREATE TABLE IF NOT EXISTS outbox (
        stream_id TEXT NOT NULL,
        seq INTEGER NOT NULL,
        event_id TEXT NOT NULL,
        record TEXT NOT NULL,
        PRIMARY KEY (stream_id, seq)
    );

    CREATE TABLE IF NOT EXISTS verification_evidence (
        evidence_id TEXT PRIMARY KEY,
        verification_run_id TEXT NOT NULL,
        record TEXT NOT NULL,
        UNIQUE (verification_run_id)
    );

    CREATE TABLE IF NOT EXISTS transition_log (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        marker_id TEXT,
        entity TEXT NOT NULL,
        entity_id TEXT NOT NULL,
        from_state TEXT,
        to_state TEXT NOT NULL,
        at TEXT NOT NULL,
        detail TEXT NOT NULL
    );
    ",
    // v2: denormalized participant on session bindings so
    // admin.session.find can resolve bindings whose execution row does
    // not exist yet (executions are only populated by M1 paths, #240).
    "
    ALTER TABLE session_bindings ADD COLUMN participant_id TEXT;
    ",
    // v3: host attach connection generations (TD 12: a new attach from the
    // same authority/target fences the previous connection).
    "
    CREATE TABLE IF NOT EXISTS host_connections (
        host_instance_id TEXT PRIMARY KEY,
        authority_id TEXT NOT NULL,
        target_id TEXT NOT NULL,
        connection_generation INTEGER NOT NULL,
        attached_at TEXT NOT NULL
    );
    ",
    // v4: durable operation receipts (TD 12.3 / 17). Every state-changing
    // request carries a persistent operation_id; same ID + same content
    // replays the recorded result, different content is an integrity
    // violation, and an interrupted operation is never re-executed
    // blindly (INV-07).
    "
    CREATE TABLE IF NOT EXISTS operation_receipts (
        operation_id TEXT PRIMARY KEY,
        method TEXT NOT NULL,
        params_digest TEXT NOT NULL,
        state TEXT NOT NULL,
        result TEXT,
        recorded_at TEXT NOT NULL,
        completed_at TEXT
    );
    ",
    // v5: durable terms and per-marker verification policy (TD 7.7/9).
    // Terms carry the soft/hard deadlines produced by MarkerEffects; the
    // verification policy holds the registered verifier set and the
    // consecutive-failure threshold used by evidence.record and Finish.
    "
    CREATE TABLE IF NOT EXISTS terms (
        term_id TEXT PRIMARY KEY,
        marker_id TEXT NOT NULL,
        record TEXT NOT NULL
    );

    CREATE TABLE IF NOT EXISTS verification_policies (
        marker_id TEXT PRIMARY KEY,
        record TEXT NOT NULL
    );
    ",
];

/// SQLite-backed store. `Mutex` serializes writers; reads take `&self`.
pub struct SqliteStore {
    conn: Mutex<Connection>,
}

/// Result of `SqliteStore::create_delivery`.
pub enum DeliveryCreate {
    /// New record inserted and driven through the requested steps.
    Created(Delivery),
    /// `delivery_id` already existed; the stored record is returned
    /// untouched (idempotent replay).
    Existing(Delivery),
}

/// Result of `SqliteStore::attach_host_connection`.
pub enum AttachOutcome {
    /// New connection generation assigned; the previous attach is fenced.
    Attached(u64),
    /// The presented generation is behind the recorded one.
    Stale { current: u64 },
    /// The recorded connection belongs to a different authority/target.
    IdentityConflict,
}

/// Lifecycle of a durable operation receipt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReceiptState {
    /// Recorded but the operation has not reported a result; a replay
    /// must reconcile rather than re-execute (INV-07).
    InFlight,
    /// The recorded result is replayed verbatim.
    Completed,
}

/// Durable record of one state-changing operation (TD 12.3).
#[derive(Debug, Clone)]
pub struct OperationReceipt {
    pub method: String,
    pub params_digest: String,
    pub state: ReceiptState,
    pub result: Option<serde_json::Value>,
}

impl SqliteStore {
    /// Opens or creates the authority database at `path` (`:memory:` for
    /// tests), applying migrations idempotently.
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        let conn = Connection::open(path).map_err(|e| StoreError::Unavailable(e.to_string()))?;
        Self::init(conn)
    }

    /// In-memory store for tests.
    pub fn in_memory() -> Result<Self, StoreError> {
        let conn =
            Connection::open_in_memory().map_err(|e| StoreError::Unavailable(e.to_string()))?;
        Self::init(conn)
    }

    fn init(conn: Connection) -> Result<Self, StoreError> {
        // Reject databases that carry Mace tables without schema metadata
        // before creating anything: an incompatible DB is never silently
        // reinitialized (TD section 17).
        let has_meta: bool = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master
                 WHERE type='table' AND name='schema_meta'",
                [],
                |r| r.get::<_, i64>(0),
            )
            .map_err(db_err)?
            > 0;
        if !has_meta {
            let stray: bool = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master
                     WHERE type='table' AND name IN (
                        'markers','participants','targets','executions',
                        'execution_grants','session_bindings','mailbox_entries',
                        'deliveries','event_streams','events','stream_acks',
                        'outbox','verification_evidence','transition_log',
                        'host_connections','operation_receipts')",
                    [],
                    |r| r.get::<_, i64>(0),
                )
                .map_err(db_err)?
                > 0;
            if stray {
                return Err(StoreError::Corrupt(
                    "database has Mace tables but no schema_meta".into(),
                ));
            }
        }
        conn.execute_batch(
            "PRAGMA foreign_keys = ON;
             PRAGMA journal_mode = WAL;
             PRAGMA synchronous = FULL;
             PRAGMA busy_timeout = 5000;
             CREATE TABLE IF NOT EXISTS schema_meta (version INTEGER NOT NULL);",
        )
        .map_err(|e| StoreError::Unavailable(e.to_string()))?;
        let version: i64 = conn
            .query_row("SELECT version FROM schema_meta", [], |r| r.get(0))
            .unwrap_or(0);
        if version == 0 && has_meta {
            // schema_meta existed but carried no version row: the database
            // was not produced by this migration chain.
            let rows: i64 = conn
                .query_row("SELECT COUNT(*) FROM schema_meta", [], |r| r.get(0))
                .map_err(db_err)?;
            if rows == 0 {
                return Err(StoreError::Corrupt(
                    "schema_meta exists but has no version".into(),
                ));
            }
        }
        if version > SCHEMA_VERSION {
            return Err(StoreError::Corrupt(format!(
                "database schema {version} newer than supported {SCHEMA_VERSION}"
            )));
        }
        for (i, sql) in MIGRATIONS.iter().enumerate() {
            let target = i as i64 + 1;
            if version < target {
                conn.execute_batch(sql)
                    .map_err(|e| StoreError::Unavailable(e.to_string()))?;
                conn.execute("UPDATE schema_meta SET version = ?1", params![target])
                    .map_err(|e| StoreError::Unavailable(e.to_string()))?;
            }
        }
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Connection>, StoreError> {
        self.conn
            .lock()
            .map_err(|_| StoreError::Unavailable("store poisoned".into()))
    }

    // ---------- markers ----------

    pub fn insert_marker(&self, m: &Marker) -> Result<(), StoreError> {
        let c = self.lock()?;
        let tx = c.unchecked_transaction().map_err(db_err)?;
        insert_marker_tx(&tx, m)?;
        tx.commit().map_err(db_err)
    }

    /// CAS update: succeeds only when stored revision AND generation match.
    /// The caller must have already applied the domain transition.
    pub fn cas_update_marker(
        &self,
        m: &Marker,
        expected_revision: u64,
        expected_generation: u64,
    ) -> Result<(), StoreError> {
        self.cas_update_marker_with_term(m, expected_revision, expected_generation, None)
    }

    /// CAS update that also persists a newly issued [`Term`] in the same
    /// transaction (TD 9: term deadlines are authoritative state).
    pub fn cas_update_marker_with_term(
        &self,
        m: &Marker,
        expected_revision: u64,
        expected_generation: u64,
        new_term: Option<&Term>,
    ) -> Result<(), StoreError> {
        let c = self.lock()?;
        let tx = c.unchecked_transaction().map_err(db_err)?;
        let n = tx
            .execute(
                "UPDATE markers SET status=?2, current_generation=?3,
                    bearer_execution_id=?4, current_term_id=?5, term_seq=?6,
                    consecutive_terms=?7, lease_state=?8, term_budget=?9,
                    active_transfer_id=?10, committed_transfer_id=?11,
                    revision=?12, objective_anchor=?13, policy_ref=?14,
                    record=?17
                 WHERE marker_id=?1 AND revision=?15 AND current_generation=?16",
                params![
                    m.marker_id.to_string(),
                    serde_json::to_string(&m.status)
                        .map_err(|e| StoreError::Corrupt(e.to_string()))?,
                    m.current_generation as i64,
                    m.bearer_execution_id.map(|e| e.to_string()),
                    m.current_term_id.map(|e| e.to_string()),
                    m.term_seq as i64,
                    m.consecutive_terms as i64,
                    serde_json::to_string(&m.lease_state)
                        .map_err(|e| StoreError::Corrupt(e.to_string()))?,
                    serde_json::to_string(&m.term_budget)
                        .map_err(|e| StoreError::Corrupt(e.to_string()))?,
                    m.active_transfer_id.map(|e| e.to_string()),
                    m.committed_transfer_id.map(|e| e.to_string()),
                    m.revision as i64,
                    serde_json::to_string(&m.objective_anchor)
                        .map_err(|e| StoreError::Corrupt(e.to_string()))?,
                    m.policy_ref,
                    expected_revision as i64,
                    expected_generation as i64,
                    serde_json::to_string(m).map_err(|e| StoreError::Corrupt(e.to_string()))?,
                ],
            )
            .map_err(db_err)?;
        if n == 0 {
            // Distinguish missing vs conflict for callers.
            let exists: bool = tx
                .query_row(
                    "SELECT 1 FROM markers WHERE marker_id=?1",
                    params![m.marker_id.to_string()],
                    |_| Ok(true),
                )
                .optional()
                .map_err(db_err)?
                .unwrap_or(false);
            if !exists {
                return Err(StoreError::NotFound);
            }
            let (rev, generation): (i64, i64) = tx
                .query_row(
                    "SELECT revision, current_generation FROM markers WHERE marker_id=?1",
                    params![m.marker_id.to_string()],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .map_err(db_err)?;
            let _ = generation;
            return Err(StoreError::CasConflict {
                expected: expected_revision,
                actual: rev as u64,
            });
        }
        if let Some(term) = new_term {
            insert_term_tx(&tx, term)?;
        }
        tx.commit().map_err(db_err)
    }

    pub fn get_marker(&self, id: MarkerId) -> Result<Option<Marker>, StoreError> {
        let c = self.lock()?;
        c.query_row(
            "SELECT record FROM markers WHERE marker_id=?1",
            params![id.to_string()],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .map_err(db_err)?
        .map(|s| serde_json::from_str(&s).map_err(|e| StoreError::Corrupt(e.to_string())))
        .transpose()
    }

    // ---------- terms ----------

    pub fn get_term(&self, id: TermId) -> Result<Option<Term>, StoreError> {
        let c = self.lock()?;
        c.query_row(
            "SELECT record FROM terms WHERE term_id=?1",
            params![id.to_string()],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .map_err(db_err)?
        .map(|s| serde_json::from_str(&s).map_err(|e| StoreError::Corrupt(e.to_string())))
        .transpose()
    }

    /// All terms issued for a marker, oldest first (term_seq order is not
    /// guaranteed by insertion, so sort by the recorded sequence).
    pub fn list_terms(&self, marker_id: MarkerId) -> Result<Vec<Term>, StoreError> {
        let c = self.lock()?;
        let mut stmt = c
            .prepare("SELECT record FROM terms WHERE marker_id=?1")
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![marker_id.to_string()], |r| r.get::<_, String>(0))
            .map_err(db_err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db_err)?;
        let mut terms = rows
            .iter()
            .map(|s| {
                serde_json::from_str::<Term>(s).map_err(|e| StoreError::Corrupt(e.to_string()))
            })
            .collect::<Result<Vec<_>, _>>()?;
        terms.sort_by_key(|t| t.term_seq);
        Ok(terms)
    }

    // markers.record is kept in sync via insert_marker_tx; we store the full
    // marker JSON in `record` for simple reads and keep indexed columns for CAS.

    pub fn list_markers(&self, status: Option<MarkerStatus>) -> Result<Vec<MarkerId>, StoreError> {
        let c = self.lock()?;
        let mut stmt = if status.is_some() {
            c.prepare("SELECT marker_id FROM markers WHERE status=?1 ORDER BY marker_id")
                .map_err(db_err)?
        } else {
            c.prepare("SELECT marker_id FROM markers ORDER BY marker_id")
                .map_err(db_err)?
        };
        let rows = if let Some(s) = status {
            let s = serde_json::to_string(&s).map_err(|e| StoreError::Corrupt(e.to_string()))?;
            stmt.query_map(params![s], |r| r.get::<_, String>(0))
                .map_err(db_err)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(db_err)?
        } else {
            stmt.query_map([], |r| r.get::<_, String>(0))
                .map_err(db_err)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(db_err)?
        };
        rows.iter()
            .map(|s| {
                s.parse::<MarkerId>()
                    .map_err(|_| StoreError::Corrupt("bad marker id".into()))
            })
            .collect()
    }

    // ---------- participants / targets / executions ----------

    pub fn upsert_participant(&self, p: &Participant) -> Result<(), StoreError> {
        let c = self.lock()?;
        let record = serde_json::to_string(p).map_err(|e| StoreError::Corrupt(e.to_string()))?;
        c.execute(
            "INSERT INTO participants (participant_id, record) VALUES (?1, ?2)
             ON CONFLICT(participant_id) DO UPDATE SET record=excluded.record",
            params![p.participant_id.to_string(), record],
        )
        .map_err(db_err)?;
        Ok(())
    }

    pub fn get_participant(&self, id: ParticipantId) -> Result<Option<Participant>, StoreError> {
        let c = self.lock()?;
        c.query_row(
            "SELECT record FROM participants WHERE participant_id=?1",
            params![id.to_string()],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .map_err(db_err)?
        .map(|s| serde_json::from_str(&s).map_err(|e| StoreError::Corrupt(e.to_string())))
        .transpose()
    }

    pub fn upsert_target(&self, t: &Target) -> Result<(), StoreError> {
        let c = self.lock()?;
        let record = serde_json::to_string(t).map_err(|e| StoreError::Corrupt(e.to_string()))?;
        c.execute(
            "INSERT INTO targets (target_id, identity_fingerprint, record) VALUES (?1, ?2, ?3)
             ON CONFLICT(target_id) DO UPDATE SET record=excluded.record,
                identity_fingerprint=excluded.identity_fingerprint",
            params![t.target_id.to_string(), t.identity_fingerprint, record],
        )
        .map_err(db_err)?;
        Ok(())
    }

    pub fn get_target(&self, id: TargetId) -> Result<Option<Target>, StoreError> {
        let c = self.lock()?;
        c.query_row(
            "SELECT record FROM targets WHERE target_id=?1",
            params![id.to_string()],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .map_err(db_err)?
        .map(|s| serde_json::from_str(&s).map_err(|e| StoreError::Corrupt(e.to_string())))
        .transpose()
    }

    pub fn upsert_execution(&self, e: &Execution) -> Result<(), StoreError> {
        let c = self.lock()?;
        let record = serde_json::to_string(e).map_err(|e| StoreError::Corrupt(e.to_string()))?;
        c.execute(
            "INSERT INTO executions (execution_id, marker_id, participant_id, target_id, record)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(execution_id) DO UPDATE SET record=excluded.record",
            params![
                e.execution_id.to_string(),
                e.marker_id.to_string(),
                e.participant_id.to_string(),
                e.target_id.to_string(),
                record
            ],
        )
        .map_err(db_err)?;
        Ok(())
    }

    pub fn get_execution(&self, id: ExecutionId) -> Result<Option<Execution>, StoreError> {
        let c = self.lock()?;
        c.query_row(
            "SELECT record FROM executions WHERE execution_id=?1",
            params![id.to_string()],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .map_err(db_err)?
        .map(|s| serde_json::from_str(&s).map_err(|e| StoreError::Corrupt(e.to_string())))
        .transpose()
    }

    /// All executions recorded for a marker (registry scan for governance
    /// candidate selection).
    pub fn list_executions(&self, marker_id: MarkerId) -> Result<Vec<Execution>, StoreError> {
        let c = self.lock()?;
        let mut stmt = c
            .prepare("SELECT record FROM executions WHERE marker_id=?1 ORDER BY rowid")
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![marker_id.to_string()], |r| r.get::<_, String>(0))
            .map_err(db_err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db_err)?;
        rows.iter()
            .map(|s| {
                serde_json::from_str::<Execution>(s).map_err(|e| StoreError::Corrupt(e.to_string()))
            })
            .collect()
    }

    /// All registered participants (wait-condition registry for governance).
    pub fn list_participants(&self) -> Result<Vec<Participant>, StoreError> {
        let c = self.lock()?;
        let mut stmt = c
            .prepare("SELECT record FROM participants ORDER BY rowid")
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(db_err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db_err)?;
        rows.iter()
            .map(|s| {
                serde_json::from_str::<Participant>(s)
                    .map_err(|e| StoreError::Corrupt(e.to_string()))
            })
            .collect()
    }

    /// Finds the execution recorded for a native invocation id on a marker
    /// (idempotent replay lookup for `invocation.request`, TD 5.5).
    pub fn execution_for_invocation(
        &self,
        marker: MarkerId,
        invocation: InvocationId,
    ) -> Result<Option<Execution>, StoreError> {
        let c = self.lock()?;
        let mut stmt = c
            .prepare("SELECT record FROM executions WHERE marker_id=?1")
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![marker.to_string()], |r| r.get::<_, String>(0))
            .map_err(db_err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db_err)?;
        for s in rows {
            let e: Execution =
                serde_json::from_str(&s).map_err(|er| StoreError::Corrupt(er.to_string()))?;
            if e.native_invocation_ref == Some(invocation) {
                return Ok(Some(e));
            }
        }
        Ok(None)
    }

    /// Atomically records a new execution and its first grant (TD 5.5:
    /// the permission decision and the external execution correspondence
    /// commit in one transaction). The grant must be `grant_seq` 1 for the
    /// same execution.
    pub fn create_execution_with_grant(
        &self,
        e: &Execution,
        g: &ExecutionGrant,
    ) -> Result<(), StoreError> {
        if g.execution_id != e.execution_id || g.grant_seq != 1 {
            return Err(StoreError::ConstraintViolation(
                "first grant must be grant_seq 1 for the same execution".into(),
            ));
        }
        let c = self.lock()?;
        let tx = c.unchecked_transaction().map_err(db_err)?;
        let erec = serde_json::to_string(e).map_err(|er| StoreError::Corrupt(er.to_string()))?;
        tx.execute(
            "INSERT INTO executions (execution_id, marker_id, participant_id, target_id, record)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                e.execution_id.to_string(),
                e.marker_id.to_string(),
                e.participant_id.to_string(),
                e.target_id.to_string(),
                erec
            ],
        )
        .map_err(db_err)?;
        let grec = serde_json::to_string(g).map_err(|er| StoreError::Corrupt(er.to_string()))?;
        tx.execute(
            "INSERT INTO execution_grants (grant_id, execution_id, grant_seq, record)
             VALUES (?1, ?2, ?3, ?4)",
            params![
                g.grant_id.to_string(),
                g.execution_id.to_string(),
                g.grant_seq as i64,
                grec
            ],
        )
        .map_err(db_err)?;
        tx.commit().map_err(db_err)
    }

    // ---------- execution grants ----------

    /// Appends a grant to the execution's history (TD section 9/17).
    /// `grant_seq` must be strictly greater than every recorded seq for the
    /// execution; each update issues a new `grant_id` and revokes the
    /// previous grant via [`SqliteStore::revoke_grant`].
    pub fn record_grant(&self, grant: &ExecutionGrant) -> Result<(), StoreError> {
        let c = self.lock()?;
        let tx = c.unchecked_transaction().map_err(db_err)?;
        let max_seq: Option<i64> = tx
            .query_row(
                "SELECT MAX(grant_seq) FROM execution_grants WHERE execution_id=?1",
                params![grant.execution_id.to_string()],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_err)?
            .flatten();
        if let Some(max) = max_seq {
            if grant.grant_seq as i64 <= max {
                return Err(StoreError::ConstraintViolation(format!(
                    "grant_seq {} does not exceed recorded max {max}",
                    grant.grant_seq
                )));
            }
        }
        let record =
            serde_json::to_string(grant).map_err(|e| StoreError::Corrupt(e.to_string()))?;
        tx.execute(
            "INSERT INTO execution_grants (grant_id, execution_id, grant_seq, record)
             VALUES (?1, ?2, ?3, ?4)",
            params![
                grant.grant_id.to_string(),
                grant.execution_id.to_string(),
                grant.grant_seq as i64,
                record
            ],
        )
        .map_err(|e| {
            if e.to_string().contains("UNIQUE") {
                StoreError::ConstraintViolation("grant id or seq already recorded".into())
            } else {
                db_err(e)
            }
        })?;
        tx.commit().map_err(db_err)
    }

    /// Full grant history for an execution, ordered by `grant_seq`.
    pub fn grants_for_execution(
        &self,
        execution_id: ExecutionId,
    ) -> Result<Vec<ExecutionGrant>, StoreError> {
        let c = self.lock()?;
        let mut stmt = c
            .prepare(
                "SELECT record FROM execution_grants WHERE execution_id=?1
                 ORDER BY grant_seq",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![execution_id.to_string()], |r| r.get::<_, String>(0))
            .map_err(db_err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db_err)?;
        rows.iter()
            .map(|s| serde_json::from_str(s).map_err(|e| StoreError::Corrupt(e.to_string())))
            .collect()
    }

    /// Marks a recorded grant revoked. Revocation is a new fact on the
    /// existing history row, not a deletion (TD section 9).
    pub fn revoke_grant(&self, grant_id: GrantId) -> Result<(), StoreError> {
        let c = self.lock()?;
        let s: Option<String> = c
            .query_row(
                "SELECT record FROM execution_grants WHERE grant_id=?1",
                params![grant_id.to_string()],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_err)?;
        let mut grant: ExecutionGrant = match s {
            Some(s) => serde_json::from_str(&s).map_err(|e| StoreError::Corrupt(e.to_string()))?,
            None => return Err(StoreError::NotFound),
        };
        grant.revoked = true;
        let record =
            serde_json::to_string(&grant).map_err(|e| StoreError::Corrupt(e.to_string()))?;
        c.execute(
            "UPDATE execution_grants SET record=?2 WHERE grant_id=?1",
            params![grant_id.to_string(), record],
        )
        .map_err(db_err)?;
        Ok(())
    }

    // ---------- mailbox ----------

    /// Appends a mailbox entry, assigning the next sequence for the marker
    /// inside the same transaction as the audit record.
    pub fn append_mailbox(&self, entry: &MailboxEntry) -> Result<u64, StoreError> {
        let c = self.lock()?;
        let tx = c.unchecked_transaction().map_err(db_err)?;
        let seq: i64 = tx
            .query_row(
                "SELECT COALESCE(MAX(mailbox_sequence),0)+1 FROM mailbox_entries WHERE marker_id=?1",
                params![entry.marker_id.to_string()],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        let mut e = entry.clone();
        e.mailbox_sequence = seq as u64;
        let record = serde_json::to_string(&e).map_err(|er| StoreError::Corrupt(er.to_string()))?;
        tx.execute(
            "INSERT INTO mailbox_entries (message_id, marker_id, mailbox_sequence, record)
             VALUES (?1, ?2, ?3, ?4)",
            params![
                e.message_id.to_string(),
                e.marker_id.to_string(),
                seq,
                record
            ],
        )
        .map_err(db_err)?;
        tx.commit().map_err(db_err)?;
        Ok(seq as u64)
    }

    pub fn unprocessed_mailbox(&self, marker: MarkerId) -> Result<Vec<MailboxEntry>, StoreError> {
        let c = self.lock()?;
        let mut stmt = c
            .prepare(
                "SELECT record FROM mailbox_entries WHERE marker_id=?1
                 ORDER BY mailbox_sequence",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![marker.to_string()], |r| r.get::<_, String>(0))
            .map_err(db_err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db_err)?;
        rows.iter()
            .map(|s| {
                serde_json::from_str::<MailboxEntry>(s)
                    .map_err(|e| StoreError::Corrupt(e.to_string()))
            })
            .filter(|e| match e {
                Ok(entry) => !entry.processed,
                Err(_) => true,
            })
            .collect()
    }

    pub fn mark_mailbox_processed(&self, message_id: MessageId) -> Result<(), StoreError> {
        let c = self.lock()?;
        let mut entry: MailboxEntry = c
            .query_row(
                "SELECT record FROM mailbox_entries WHERE message_id=?1",
                params![message_id.to_string()],
                |r| r.get::<_, String>(0),
            )
            .optional()
            .map_err(db_err)?
            .map(|s| serde_json::from_str(&s).map_err(|e| StoreError::Corrupt(e.to_string())))
            .transpose()?
            .ok_or(StoreError::NotFound)?;
        entry.processed = true;
        let record =
            serde_json::to_string(&entry).map_err(|e| StoreError::Corrupt(e.to_string()))?;
        c.execute(
            "UPDATE mailbox_entries SET record=?2 WHERE message_id=?1",
            params![message_id.to_string(), record],
        )
        .map_err(db_err)?;
        Ok(())
    }

    /// Records the bearer generation that unprocessed mailbox entries were
    /// delivered to (TD 15.3: the transfer commit carries the mailbox
    /// delivery generation). Only unprocessed entries are restamped;
    /// processed entries keep their history. Entries stay retrievable by
    /// `unprocessed_mailbox` regardless of bearer ownership.
    pub fn stamp_mailbox_delivery(
        &self,
        marker: MarkerId,
        generation: u64,
    ) -> Result<u64, StoreError> {
        let c = self.lock()?;
        let mut stmt = c
            .prepare("SELECT message_id, record FROM mailbox_entries WHERE marker_id=?1")
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![marker.to_string()], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })
            .map_err(db_err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db_err)?;
        let mut stamped = 0u64;
        for (message_id, record) in rows {
            let mut entry: MailboxEntry =
                serde_json::from_str(&record).map_err(|e| StoreError::Corrupt(e.to_string()))?;
            if entry.processed || entry.delivered_generation == Some(generation) {
                continue;
            }
            entry.delivered_generation = Some(generation);
            let record =
                serde_json::to_string(&entry).map_err(|e| StoreError::Corrupt(e.to_string()))?;
            c.execute(
                "UPDATE mailbox_entries SET record=?2 WHERE message_id=?1",
                params![message_id, record],
            )
            .map_err(db_err)?;
            stamped += 1;
        }
        Ok(stamped)
    }

    // ---------- deliveries ----------

    /// Atomically inserts `delivery` and drives it through `steps`
    /// (state-machine events applied in order), writing one audit row per
    /// step, all in a single transaction. If a row with the same
    /// `delivery_id` already exists nothing is written and the stored
    /// record is returned, so a concurrent or replayed submit cannot
    /// overwrite a progressed delivery and a crash before commit leaves
    /// no partial record for replay to trip over.
    pub fn create_delivery(
        &self,
        delivery: &Delivery,
        steps: &[(DeliveryEvent, Option<&str>)],
    ) -> Result<DeliveryCreate, StoreError> {
        let c = self.lock()?;
        let tx = c.unchecked_transaction().map_err(db_err)?;

        let existing: Option<String> = tx
            .query_row(
                "SELECT record FROM deliveries WHERE delivery_id=?1",
                params![delivery.delivery_id.to_string()],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_err)?;
        if let Some(s) = existing {
            let d: Delivery =
                serde_json::from_str(&s).map_err(|e| StoreError::Corrupt(e.to_string()))?;
            // Same operation ID with different content is an integrity
            // violation (F-26 / TD 12.3), not a silent replay: only the
            // immutable submit content is compared, since state/attempt
            // legitimately advance after acceptance.
            if !same_delivery_content(&d, delivery) {
                return Err(StoreError::ConstraintViolation(
                    "delivery id reused with different content".into(),
                ));
            }
            return Ok(DeliveryCreate::Existing(d));
        }

        // INV-03 generation fencing is re-validated inside this
        // transaction: the marker must exist, be non-terminal, and sit at
        // the generation the submitter pinned. A concurrent marker commit
        // between the caller's pre-check and this insert cannot slip a
        // stale delivery through.
        let (status_json, generation): (String, i64) = tx
            .query_row(
                "SELECT status, current_generation FROM markers WHERE marker_id=?1",
                params![delivery.marker_id.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(db_err)?
            .ok_or(StoreError::NotFound)?;
        let status: MarkerStatus =
            serde_json::from_str(&status_json).map_err(|e| StoreError::Corrupt(e.to_string()))?;
        if status.is_terminal() {
            return Err(StoreError::ConstraintViolation("marker is terminal".into()));
        }
        if generation as u64 != delivery.expected_generation {
            return Err(StoreError::CasConflict {
                expected: delivery.expected_generation,
                actual: generation as u64,
            });
        }

        let mut rec = delivery.clone();
        let mut audits = Vec::with_capacity(steps.len());
        for (event, actor) in steps {
            let from = rec.state;
            rec.state = apply_delivery(from, event)
                .map_err(|e| StoreError::ConstraintViolation(e.to_string()))?;
            audits.push(TransitionRecord {
                marker_id: Some(rec.marker_id),
                entity: "delivery".into(),
                entity_id: rec.delivery_id.to_string(),
                from_state: Some(format!("{from:?}")),
                to_state: format!("{:?}", rec.state),
                at: Timestamp(time::OffsetDateTime::now_utc().unix_timestamp()),
                detail: serde_json::json!({
                    "event": serde_json::to_value(event).unwrap_or(serde_json::Value::Null),
                    "actor": actor,
                }),
            });
        }

        let record = serde_json::to_string(&rec).map_err(|e| StoreError::Corrupt(e.to_string()))?;
        tx.execute(
            "INSERT INTO deliveries (delivery_id, marker_id, operation_id, payload_digest, record)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                rec.delivery_id.to_string(),
                rec.marker_id.to_string(),
                rec.delivery_id.to_string(),
                rec.payload_digest,
                record
            ],
        )
        .map_err(db_err)?;
        for a in &audits {
            Self::record_transition_tx(&tx, a)?;
        }
        tx.commit().map_err(db_err)?;
        Ok(DeliveryCreate::Created(rec))
    }

    /// Atomically applies one delivery event: reads the stored record,
    /// validates the transition, persists the updated record and the
    /// audit row in a single transaction, so a stale reader cannot
    /// overwrite a concurrently completed delivery and the audit row
    /// cannot be lost after the record write.
    pub fn apply_delivery_event(
        &self,
        delivery_id: DeliveryId,
        event: &DeliveryEvent,
        actor: Option<&str>,
        result_ref: Option<&str>,
        result_digest: Option<&str>,
    ) -> Result<(DeliveryId, DeliveryState), StoreError> {
        let c = self.lock()?;
        let tx = c.unchecked_transaction().map_err(db_err)?;
        let s: Option<String> = tx
            .query_row(
                "SELECT record FROM deliveries WHERE delivery_id=?1",
                params![delivery_id.to_string()],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_err)?;
        let mut d: Delivery = s
            .map(|s| serde_json::from_str(&s).map_err(|e| StoreError::Corrupt(e.to_string())))
            .transpose()?
            .ok_or(StoreError::NotFound)?;
        let from = d.state;
        d.state = apply_delivery(from, event)
            .map_err(|e| StoreError::ConstraintViolation(e.to_string()))?;
        if result_ref.is_some() || result_digest.is_some() {
            d.result_ref = result_ref.map(str::to_string);
            d.result_digest = result_digest.map(str::to_string);
        }
        let record = serde_json::to_string(&d).map_err(|e| StoreError::Corrupt(e.to_string()))?;
        tx.execute(
            "UPDATE deliveries SET record=?2 WHERE delivery_id=?1",
            params![delivery_id.to_string(), record],
        )
        .map_err(db_err)?;
        Self::record_transition_tx(
            &tx,
            &TransitionRecord {
                marker_id: Some(d.marker_id),
                entity: "delivery".into(),
                entity_id: d.delivery_id.to_string(),
                from_state: Some(format!("{from:?}")),
                to_state: format!("{:?}", d.state),
                at: Timestamp(time::OffsetDateTime::now_utc().unix_timestamp()),
                detail: serde_json::json!({
                    "event": serde_json::to_value(event).unwrap_or(serde_json::Value::Null),
                    "actor": actor,
                }),
            },
        )?;
        tx.commit().map_err(db_err)?;
        Ok((d.delivery_id, d.state))
    }

    pub fn upsert_delivery(&self, d: &Delivery) -> Result<(), StoreError> {
        let c = self.lock()?;
        let record = serde_json::to_string(d).map_err(|e| StoreError::Corrupt(e.to_string()))?;
        c.execute(
            "INSERT INTO deliveries (delivery_id, marker_id, operation_id, payload_digest, record)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(delivery_id) DO UPDATE SET record=excluded.record",
            params![
                d.delivery_id.to_string(),
                d.marker_id.to_string(),
                d.delivery_id.to_string(), // operation id tracked separately if provided
                d.payload_digest,
                record
            ],
        )
        .map_err(db_err)?;
        Ok(())
    }

    pub fn get_delivery(&self, id: DeliveryId) -> Result<Option<Delivery>, StoreError> {
        let c = self.lock()?;
        c.query_row(
            "SELECT record FROM deliveries WHERE delivery_id=?1",
            params![id.to_string()],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .map_err(db_err)?
        .map(|s| serde_json::from_str(&s).map_err(|e| StoreError::Corrupt(e.to_string())))
        .transpose()
    }

    /// Lists durable deliveries, optionally scoped to one marker.
    /// Ordering is insertion order (rowid); filtering by address/state is
    /// left to the caller.
    pub fn list_deliveries(
        &self,
        marker_id: Option<MarkerId>,
    ) -> Result<Vec<Delivery>, StoreError> {
        let c = self.lock()?;
        let records: Vec<String> = if let Some(m) = marker_id {
            let mut stmt = c
                .prepare("SELECT record FROM deliveries WHERE marker_id=?1 ORDER BY rowid")
                .map_err(db_err)?;
            stmt.query_map(params![m.to_string()], |r| r.get::<_, String>(0))
                .map_err(db_err)?
                .collect::<Result<_, _>>()
                .map_err(db_err)?
        } else {
            let mut stmt = c
                .prepare("SELECT record FROM deliveries ORDER BY rowid")
                .map_err(db_err)?;
            stmt.query_map([], |r| r.get::<_, String>(0))
                .map_err(db_err)?
                .collect::<Result<_, _>>()
                .map_err(db_err)?
        };
        records
            .into_iter()
            .map(|s| serde_json::from_str(&s).map_err(|e| StoreError::Corrupt(e.to_string())))
            .collect()
    }

    // ---------- session bindings ----------

    /// Reserves a session binding; the partial unique index enforces
    /// exclusivity per (namespace, session_ref) while unreleased (INV-13).
    pub fn reserve_session(
        &self,
        binding_id: SessionBindingId,
        namespace: &str,
        session_ref: &str,
        execution_id: ExecutionId,
        participant_id: Option<ParticipantId>,
        now: &str,
    ) -> Result<(), StoreError> {
        let c = self.lock()?;
        c.execute(
            "INSERT INTO session_bindings
                (binding_id, session_namespace, session_ref, execution_id, participant_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                binding_id.to_string(),
                namespace,
                session_ref,
                execution_id.to_string(),
                participant_id.map(|p| p.to_string()),
                now
            ],
        )
        .map_err(|e| {
            if e.to_string().contains("UNIQUE") {
                StoreError::ConstraintViolation(format!(
                    "session {namespace}/{session_ref} already reserved"
                ))
            } else {
                db_err(e)
            }
        })?;
        Ok(())
    }

    pub fn release_session(&self, binding_id: SessionBindingId) -> Result<(), StoreError> {
        let c = self.lock()?;
        c.execute(
            "UPDATE session_bindings SET released_at=?2 WHERE binding_id=?1",
            params![binding_id.to_string(), "released"],
        )
        .map_err(db_err)?;
        Ok(())
    }

    /// Active (unreleased) session binding for an execution, if any.
    /// Returns (binding_id, session_namespace, session_ref).
    pub fn active_session(
        &self,
        execution_id: ExecutionId,
    ) -> Result<Option<(SessionBindingId, String, String)>, StoreError> {
        let c = self.lock()?;
        let mut stmt = c
            .prepare(
                "SELECT binding_id, session_namespace, session_ref FROM session_bindings
                 WHERE execution_id = ?1 AND released_at IS NULL",
            )
            .map_err(db_err)?;
        let mut rows = stmt
            .query(params![execution_id.to_string()])
            .map_err(db_err)?;
        match rows.next().map_err(db_err)? {
            Some(r) => {
                let binding_id: String = r.get(0).map_err(db_err)?;
                let namespace: String = r.get(1).map_err(db_err)?;
                let session_ref: String = r.get(2).map_err(db_err)?;
                let binding_id = SessionBindingId::from_str(&binding_id)
                    .map_err(|e| StoreError::Corrupt(e.to_string()))?;
                Ok(Some((binding_id, namespace, session_ref)))
            }
            None => Ok(None),
        }
    }

    /// Active session bindings for a participant (#234): matched via the
    /// denormalized `session_bindings.participant_id` or the
    /// `executions.participant_id` join (#240).
    /// Returns (binding_id, session_namespace, session_ref, execution_id)
    /// newest first; released bindings are excluded.
    pub fn sessions_for_participant(
        &self,
        participant_id: ParticipantId,
    ) -> Result<Vec<(SessionBindingId, String, String, ExecutionId)>, StoreError> {
        let c = self.lock()?;
        let mut stmt = c
            .prepare(
                "SELECT sb.binding_id, sb.session_namespace, sb.session_ref, sb.execution_id
                 FROM session_bindings sb
                 LEFT JOIN executions e ON e.execution_id = sb.execution_id
                 WHERE sb.released_at IS NULL
                   AND (sb.participant_id = ?1 OR e.participant_id = ?1)
                 ORDER BY sb.created_at DESC",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![participant_id.to_string()], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })
            .map_err(db_err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db_err)?;
        rows.into_iter()
            .map(|(b, ns, sr, e)| {
                Ok((
                    SessionBindingId::from_str(&b)
                        .map_err(|e| StoreError::Corrupt(e.to_string()))?,
                    ns,
                    sr,
                    ExecutionId::from_str(&e).map_err(|e| StoreError::Corrupt(e.to_string()))?,
                ))
            })
            .collect()
    }

    // ---------- host connections ----------

    /// Records a `host.attach` and assigns the next connection generation
    /// (TD 12: a new attach from the same authority/target fences the
    /// previous connection; a different authority never takes over).
    /// Read-check-write runs in one transaction so concurrent attaches
    /// cannot both observe the same generation.
    pub fn attach_host_connection(
        &self,
        host_instance_id: &str,
        authority_id: &str,
        target_id: TargetId,
        presented_generation: u64,
        attached_at: &str,
    ) -> Result<AttachOutcome, StoreError> {
        let c = self.lock()?;
        let tx = c.unchecked_transaction().map_err(db_err)?;
        let existing = tx
            .query_row(
                "SELECT authority_id, target_id, connection_generation
                 FROM host_connections WHERE host_instance_id=?1",
                params![host_instance_id],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                    ))
                },
            )
            .optional()
            .map_err(db_err)?;
        let outcome = match existing {
            Some((auth, tgt, current)) => {
                if auth != authority_id || tgt != target_id.to_string() {
                    AttachOutcome::IdentityConflict
                } else if presented_generation < current as u64 {
                    AttachOutcome::Stale {
                        current: current as u64,
                    }
                } else {
                    let next = current.checked_add(1).ok_or_else(|| {
                        StoreError::Corrupt("connection generation overflow".into())
                    })?;
                    tx.execute(
                        "UPDATE host_connections
                         SET connection_generation=?2, attached_at=?3
                         WHERE host_instance_id=?1",
                        params![host_instance_id, next, attached_at],
                    )
                    .map_err(db_err)?;
                    AttachOutcome::Attached(next as u64)
                }
            }
            None => {
                let next = presented_generation
                    .checked_add(1)
                    .ok_or_else(|| StoreError::Corrupt("connection generation overflow".into()))?;
                tx.execute(
                    "INSERT INTO host_connections
                        (host_instance_id, authority_id, target_id,
                         connection_generation, attached_at)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        host_instance_id,
                        authority_id,
                        target_id.to_string(),
                        next as i64,
                        attached_at
                    ],
                )
                .map_err(db_err)?;
                AttachOutcome::Attached(next)
            }
        };
        tx.commit().map_err(db_err)?;
        Ok(outcome)
    }

    /// Current recorded connection generation for a host instance, if any.
    pub fn host_connection_generation(
        &self,
        host_instance_id: &str,
    ) -> Result<Option<u64>, StoreError> {
        let c = self.lock()?;
        Ok(c.query_row(
            "SELECT connection_generation FROM host_connections WHERE host_instance_id=?1",
            params![host_instance_id],
            |r| r.get::<_, i64>(0),
        )
        .optional()
        .map_err(db_err)?
        .map(|g| g as u64))
    }

    // ---------- operation receipts ----------

    /// Reads the durable receipt for `operation_id`, if any.
    pub fn operation_receipt(
        &self,
        operation_id: OperationId,
    ) -> Result<Option<OperationReceipt>, StoreError> {
        let c = self.lock()?;
        let row = c
            .query_row(
                "SELECT method, params_digest, state, result
                 FROM operation_receipts WHERE operation_id=?1",
                params![operation_id.to_string()],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, Option<String>>(3)?,
                    ))
                },
            )
            .optional()
            .map_err(db_err)?;
        row.map(|(method, digest, state, result)| {
            let state = match state.as_str() {
                "completed" => ReceiptState::Completed,
                _ => ReceiptState::InFlight,
            };
            let result = result
                .map(|s| serde_json::from_str(&s).map_err(|e| StoreError::Corrupt(e.to_string())))
                .transpose()?;
            Ok(OperationReceipt {
                method,
                params_digest: digest,
                state,
                result,
            })
        })
        .transpose()
    }

    /// Records an in-flight receipt before the operation runs. Returns
    /// `false` when a receipt already exists (concurrent duplicate); the
    /// caller must re-read and apply replay rules.
    pub fn record_operation_receipt(
        &self,
        operation_id: OperationId,
        method: &str,
        params_digest: &str,
        recorded_at: &str,
    ) -> Result<bool, StoreError> {
        let c = self.lock()?;
        let n = c
            .execute(
                "INSERT OR IGNORE INTO operation_receipts
                    (operation_id, method, params_digest, state, result,
                     recorded_at, completed_at)
                 VALUES (?1, ?2, ?3, 'in_flight', NULL, ?4, NULL)",
                params![operation_id.to_string(), method, params_digest, recorded_at],
            )
            .map_err(db_err)?;
        Ok(n == 1)
    }

    /// Marks an in-flight receipt completed with its recorded result.
    pub fn complete_operation_receipt(
        &self,
        operation_id: OperationId,
        result: &serde_json::Value,
        completed_at: &str,
    ) -> Result<(), StoreError> {
        let c = self.lock()?;
        let result_json =
            serde_json::to_string(result).map_err(|e| StoreError::Corrupt(e.to_string()))?;
        c.execute(
            "UPDATE operation_receipts
             SET state='completed', result=?2, completed_at=?3
             WHERE operation_id=?1 AND state='in_flight'",
            params![operation_id.to_string(), result_json, completed_at],
        )
        .map_err(db_err)?;
        Ok(())
    }

    /// Removes an in-flight receipt after the operation reported an error,
    /// so a clean retry is not blocked by a phantom in-flight record.
    pub fn abort_operation_receipt(&self, operation_id: OperationId) -> Result<(), StoreError> {
        let c = self.lock()?;
        c.execute(
            "DELETE FROM operation_receipts
             WHERE operation_id=?1 AND state='in_flight'",
            params![operation_id.to_string()],
        )
        .map_err(db_err)?;
        Ok(())
    }

    // ---------- verification policy ----------

    pub fn upsert_verification_policy(
        &self,
        marker_id: MarkerId,
        policy: &VerificationPolicy,
    ) -> Result<(), StoreError> {
        let c = self.lock()?;
        let record =
            serde_json::to_string(policy).map_err(|e| StoreError::Corrupt(e.to_string()))?;
        c.execute(
            "INSERT INTO verification_policies (marker_id, record) VALUES (?1, ?2)
             ON CONFLICT(marker_id) DO UPDATE SET record=excluded.record",
            params![marker_id.to_string(), record],
        )
        .map_err(db_err)?;
        Ok(())
    }

    pub fn get_verification_policy(
        &self,
        marker_id: MarkerId,
    ) -> Result<Option<VerificationPolicy>, StoreError> {
        let c = self.lock()?;
        c.query_row(
            "SELECT record FROM verification_policies WHERE marker_id=?1",
            params![marker_id.to_string()],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .map_err(db_err)?
        .map(|s| serde_json::from_str(&s).map_err(|e| StoreError::Corrupt(e.to_string())))
        .transpose()
    }

    // ---------- evidence ----------

    /// Persists verification evidence with TD 7.7 uniqueness: replay is
    /// idempotent only for byte-identical content; reusing an evidence ID or
    /// run ID for different content is an integrity violation (F-26).
    pub fn record_evidence(&self, e: &VerificationResult) -> Result<bool, StoreError> {
        let c = self.lock()?;
        let record = serde_json::to_string(e).map_err(|er| StoreError::Corrupt(er.to_string()))?;
        let tx = c.unchecked_transaction().map_err(db_err)?;
        for sql in [
            "SELECT record FROM verification_evidence WHERE evidence_id=?1",
            "SELECT record FROM verification_evidence WHERE verification_run_id=?1",
        ] {
            let key = if sql.contains("evidence_id") {
                e.evidence_id.to_string()
            } else {
                e.verification_run_id.clone()
            };
            if let Some(existing_json) = tx
                .query_row(sql, params![key], |r| r.get::<_, String>(0))
                .optional()
                .map_err(db_err)?
            {
                let existing: VerificationResult = serde_json::from_str(&existing_json)
                    .map_err(|er| StoreError::Corrupt(er.to_string()))?;
                if existing == *e {
                    return Ok(false);
                }
                return Err(StoreError::ConstraintViolation(
                    "verification evidence id/run reused with different content".into(),
                ));
            }
        }
        tx.execute(
            "INSERT INTO verification_evidence
                (evidence_id, verification_run_id, record)
             VALUES (?1, ?2, ?3)",
            params![e.evidence_id.to_string(), e.verification_run_id, record],
        )
        .map_err(db_err)?;
        tx.commit().map_err(db_err)?;
        Ok(true)
    }

    pub fn get_evidence(&self, id: EvidenceId) -> Result<Option<VerificationResult>, StoreError> {
        let c = self.lock()?;
        c.query_row(
            "SELECT record FROM verification_evidence WHERE evidence_id=?1",
            params![id.to_string()],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .map_err(db_err)?
        .map(|s| serde_json::from_str(&s).map_err(|e| StoreError::Corrupt(e.to_string())))
        .transpose()
    }

    pub fn get_evidence_by_run_id(
        &self,
        run_id: &str,
    ) -> Result<Option<VerificationResult>, StoreError> {
        let c = self.lock()?;
        c.query_row(
            "SELECT record FROM verification_evidence WHERE verification_run_id=?1",
            params![run_id],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .map_err(db_err)?
        .map(|s| serde_json::from_str(&s).map_err(|e| StoreError::Corrupt(e.to_string())))
        .transpose()
    }

    /// All evidence recorded for a marker (unordered; callers sort when
    /// ordering matters).
    pub fn list_evidence(
        &self,
        marker_id: MarkerId,
    ) -> Result<Vec<VerificationResult>, StoreError> {
        let c = self.lock()?;
        let mut stmt = c
            .prepare("SELECT record FROM verification_evidence")
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(db_err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db_err)?;
        let mut out = Vec::new();
        for s in &rows {
            let e: VerificationResult =
                serde_json::from_str(s).map_err(|er| StoreError::Corrupt(er.to_string()))?;
            if e.marker_id == marker_id {
                out.push(e);
            }
        }
        Ok(out)
    }

    // ---------- events / streams ----------

    pub fn ensure_stream(
        &self,
        stream_id: StreamId,
        kind: &str,
        execution_id: Option<ExecutionId>,
        marker_id: Option<MarkerId>,
    ) -> Result<(), StoreError> {
        let c = self.lock()?;
        c.execute(
            "INSERT OR IGNORE INTO event_streams (stream_id, kind, execution_id, marker_id)
             VALUES (?1, ?2, ?3, ?4)",
            params![
                stream_id.to_string(),
                kind,
                execution_id.map(|e| e.to_string()),
                marker_id.map(|m| m.to_string())
            ],
        )
        .map_err(db_err)?;
        Ok(())
    }

    /// Appends an event to its stream, registering the stream row on first
    /// use. At-least-once ingest semantics (TD 13): an identical
    /// `(stream_id, seq, event_id)` replay is deduplicated, while reusing a
    /// seq or event_id for different content is an integrity violation.
    /// Receipt, stream cursor and dedup state commit in one transaction.
    pub fn append_event(
        &self,
        event: &mace_protocol::types::EventEnvelope,
        stream_kind: &str,
    ) -> Result<(), StoreError> {
        let c = self.lock()?;
        let tx = c.unchecked_transaction().map_err(db_err)?;
        let sid = event.stream_id.to_string();
        let seq = event.seq as i64;
        let eid = event.event_id.to_string();
        // Dedup: same (stream_id, seq, event_id, content) is an
        // at-least-once replay; same id/seq with different content is an
        // integrity violation (TD 13).
        let record =
            serde_json::to_string(event).map_err(|e| StoreError::Corrupt(e.to_string()))?;
        let existing: Option<(String, String)> = tx
            .query_row(
                "SELECT event_id, record FROM events WHERE stream_id=?1 AND seq=?2",
                params![sid, seq],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(db_err)?;
        if let Some((existing_eid, existing_record)) = existing {
            if existing_eid == eid && existing_record == record {
                tx.commit().map_err(db_err)?;
                return Ok(());
            }
            return Err(StoreError::ConstraintViolation(
                "event seq/id reused with different content".into(),
            ));
        }
        // Same event_id at a different seq is also an integrity violation.
        let dup_id: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM events WHERE stream_id=?1 AND event_id=?2)",
                params![sid, eid],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        if dup_id {
            return Err(StoreError::ConstraintViolation(
                "event_id reused at a different seq".into(),
            ));
        }
        tx.execute(
            "INSERT OR IGNORE INTO event_streams (stream_id, kind, latest_seq)
             VALUES (?1, ?2, 0)",
            params![sid, stream_kind],
        )
        .map_err(db_err)?;
        tx.execute(
            "INSERT INTO events (stream_id, seq, event_id, record) VALUES (?1, ?2, ?3, ?4)",
            params![sid, seq, eid, record],
        )
        .map_err(db_err)?;
        tx.execute(
            "UPDATE event_streams SET latest_seq=MAX(latest_seq, ?2) WHERE stream_id=?1",
            params![sid, seq],
        )
        .map_err(db_err)?;
        tx.commit().map_err(db_err)
    }

    /// Returns the unscoped stream of `kind` (no execution/marker scope),
    /// creating it on first use. Host-level streams such as
    /// `host_management` are singletons per store (TD 13).
    pub fn ensure_unscoped_stream(&self, kind: &str) -> Result<StreamId, StoreError> {
        let c = self.lock()?;
        if let Some(s) = c
            .query_row(
                "SELECT stream_id FROM event_streams
                 WHERE kind=?1 AND execution_id IS NULL AND marker_id IS NULL
                 ORDER BY stream_id LIMIT 1",
                params![kind],
                |r| r.get::<_, String>(0),
            )
            .optional()
            .map_err(db_err)?
        {
            return s
                .parse::<StreamId>()
                .map_err(|e| StoreError::Corrupt(e.to_string()));
        }
        let stream_id = StreamId::new();
        c.execute(
            "INSERT INTO event_streams (stream_id, kind, execution_id, marker_id, latest_seq)
             VALUES (?1, ?2, NULL, NULL, 0)",
            params![stream_id.to_string(), kind],
        )
        .map_err(db_err)?;
        Ok(stream_id)
    }

    /// Appends a locally produced event, assigning the next per-stream seq
    /// atomically in the same transaction (TD 13). Remote ingest keeps
    /// caller-assigned seq through [`SqliteStore::append_event`].
    #[allow(clippy::too_many_arguments)]
    pub fn append_event_next(
        &self,
        stream_id: StreamId,
        stream_kind: &str,
        execution_id: Option<ExecutionId>,
        kind: &str,
        payload: Option<serde_json::Value>,
        payload_digest: Option<String>,
        observed_at: String,
    ) -> Result<mace_protocol::types::EventEnvelope, StoreError> {
        let c = self.lock()?;
        let tx = c.unchecked_transaction().map_err(db_err)?;
        let sid = stream_id.to_string();
        tx.execute(
            "INSERT OR IGNORE INTO event_streams (stream_id, kind, execution_id, marker_id, latest_seq)
             VALUES (?1, ?2, ?3, NULL, 0)",
            params![sid, stream_kind, execution_id.map(|e| e.to_string())],
        )
        .map_err(db_err)?;
        let seq: i64 = tx
            .query_row(
                "SELECT COALESCE(MAX(seq), 0) + 1 FROM events WHERE stream_id=?1",
                params![sid],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        let event = mace_protocol::types::EventEnvelope {
            stream_id,
            seq: seq as u64,
            event_id: EventId::new(),
            execution_id,
            kind: kind.to_string(),
            payload,
            payload_ref: None,
            payload_digest,
            observed_at,
        };
        let record =
            serde_json::to_string(&event).map_err(|e| StoreError::Corrupt(e.to_string()))?;
        tx.execute(
            "INSERT INTO events (stream_id, seq, event_id, record) VALUES (?1, ?2, ?3, ?4)",
            params![sid, seq, event.event_id.to_string(), record],
        )
        .map_err(db_err)?;
        tx.execute(
            "UPDATE event_streams SET latest_seq=MAX(latest_seq, ?2) WHERE stream_id=?1",
            params![sid, seq],
        )
        .map_err(db_err)?;
        tx.commit().map_err(db_err)?;
        Ok(event)
    }

    /// Reads events with seq > after_seq up to limit, in order.
    pub fn read_events(
        &self,
        stream_id: StreamId,
        after_seq: u64,
        limit: u32,
    ) -> Result<Vec<mace_protocol::types::EventEnvelope>, StoreError> {
        let c = self.lock()?;
        let mut stmt = c
            .prepare(
                "SELECT record FROM events WHERE stream_id=?1 AND seq>?2
                 ORDER BY seq LIMIT ?3",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map(
                params![stream_id.to_string(), after_seq as i64, limit as i64],
                |r| r.get::<_, String>(0),
            )
            .map_err(db_err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db_err)?;
        rows.iter()
            .map(|s| {
                serde_json::from_str::<mace_protocol::types::EventEnvelope>(s)
                    .map_err(|e| StoreError::Corrupt(e.to_string()))
            })
            .collect()
    }

    /// Highest contiguous seq present for a stream, measured as the dense
    /// run starting at the lowest received seq (TD 13: only contiguous
    /// seqs may be acked — a gap stalls the cursor, it does not skip).
    pub fn contiguous_seq(&self, stream_id: StreamId) -> Result<u64, StoreError> {
        let c = self.lock()?;
        let mut stmt = c
            .prepare("SELECT seq FROM events WHERE stream_id=?1 ORDER BY seq")
            .map_err(db_err)?;
        let seqs = stmt
            .query_map(params![stream_id.to_string()], |r| r.get::<_, i64>(0))
            .map_err(db_err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db_err)?;
        let mut contiguous = 0i64;
        let mut expected: Option<i64> = None;
        for seq in seqs {
            match expected {
                None => {
                    expected = Some(seq + 1);
                    contiguous = seq;
                }
                Some(e) if seq == e => {
                    expected = Some(seq + 1);
                    contiguous = seq;
                }
                _ => break,
            }
        }
        Ok(contiguous as u64)
    }

    pub fn ack_stream(&self, stream_id: StreamId, seq: u64) -> Result<(), StoreError> {
        let c = self.lock()?;
        c.execute(
            "INSERT INTO stream_acks (stream_id, last_contiguous_seq) VALUES (?1, ?2)
             ON CONFLICT(stream_id) DO UPDATE SET last_contiguous_seq=MAX(last_contiguous_seq, excluded.last_contiguous_seq)",
            params![stream_id.to_string(), seq as i64],
        )
        .map_err(db_err)?;
        Ok(())
    }

    pub fn list_streams(&self) -> Result<Vec<(StreamId, String, u64)>, StoreError> {
        let c = self.lock()?;
        let mut stmt = c
            .prepare("SELECT stream_id, kind, latest_seq FROM event_streams ORDER BY stream_id")
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            })
            .map_err(db_err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db_err)?;
        rows.iter()
            .map(|(s, k, q)| {
                s.parse::<StreamId>()
                    .map(|id| (id, k.clone(), *q as u64))
                    .map_err(|_| StoreError::Corrupt("bad stream id".into()))
            })
            .collect()
    }

    // ---------- transitions (audit) ----------

    /// Records a transition-log entry outside the `AuthorityStore` trait
    /// (used by dispatch paths holding `&SqliteStore`).
    pub fn record_transition(&self, entry: &TransitionRecord) -> Result<(), StoreError> {
        let c = self.lock()?;
        let tx = c.unchecked_transaction().map_err(db_err)?;
        SqliteStore::record_transition_tx(&tx, entry)?;
        tx.commit().map_err(db_err)
    }

    pub fn record_transition_tx(
        conn: &Connection,
        entry: &TransitionRecord,
    ) -> Result<(), StoreError> {
        conn.execute(
            "INSERT INTO transition_log
                (marker_id, entity, entity_id, from_state, to_state, at, detail)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                entry.marker_id.map(|m| m.to_string()),
                entry.entity,
                entry.entity_id,
                entry.from_state,
                entry.to_state,
                entry.at.0.to_string(),
                serde_json::to_string(&entry.detail).unwrap_or_default()
            ],
        )
        .map_err(db_err)?;
        Ok(())
    }
}

/// Writes the full marker row (insert path used by marker creation).
fn insert_marker_tx(tx: &Connection, m: &Marker) -> Result<(), StoreError> {
    let record = serde_json::to_string(m).map_err(|e| StoreError::Corrupt(e.to_string()))?;
    tx.execute(
        "INSERT INTO markers (
            marker_id, objective_anchor, policy_ref, status, current_generation,
            bearer_execution_id, current_term_id, term_seq, consecutive_terms,
            lease_state, term_budget, active_transfer_id, committed_transfer_id,
            revision, record
         ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)",
        params![
            m.marker_id.to_string(),
            serde_json::to_string(&m.objective_anchor)
                .map_err(|e| StoreError::Corrupt(e.to_string()))?,
            m.policy_ref,
            serde_json::to_string(&m.status).map_err(|e| StoreError::Corrupt(e.to_string()))?,
            m.current_generation as i64,
            m.bearer_execution_id.map(|e| e.to_string()),
            m.current_term_id.map(|e| e.to_string()),
            m.term_seq as i64,
            m.consecutive_terms as i64,
            serde_json::to_string(&m.lease_state)
                .map_err(|e| StoreError::Corrupt(e.to_string()))?,
            serde_json::to_string(&m.term_budget)
                .map_err(|e| StoreError::Corrupt(e.to_string()))?,
            m.active_transfer_id.map(|e| e.to_string()),
            m.committed_transfer_id.map(|e| e.to_string()),
            m.revision as i64,
            record,
        ],
    )
    .map_err(db_err)?;
    Ok(())
}

/// Writes one term row inside an existing transaction.
fn insert_term_tx(tx: &Connection, t: &Term) -> Result<(), StoreError> {
    let record = serde_json::to_string(t).map_err(|e| StoreError::Corrupt(e.to_string()))?;
    tx.execute(
        "INSERT INTO terms (term_id, marker_id, record) VALUES (?1, ?2, ?3)",
        params![t.term_id.to_string(), t.marker_id.to_string(), record],
    )
    .map_err(db_err)?;
    Ok(())
}

/// Compares the immutable submit content of two delivery records. Fields
/// that legitimately change after acceptance (`state`, `attempt`,
/// `result_*`) are excluded (F-26).
fn same_delivery_content(a: &Delivery, b: &Delivery) -> bool {
    a.marker_id == b.marker_id
        && a.execution_id == b.execution_id
        && a.expected_generation == b.expected_generation
        && a.address == b.address
        && a.mode == b.mode
        && a.payload_ref == b.payload_ref
        && a.payload_digest == b.payload_digest
        && a.originator == b.originator
        && a.reply_to == b.reply_to
}

fn db_err(e: rusqlite::Error) -> StoreError {
    StoreError::Unavailable(e.to_string())
}

// Keep AuthorityStore trait implemented for API completeness; the runtime
// uses the inherent methods above for richer semantics.
impl AuthorityStore for SqliteStore {
    fn load_marker(&self, id: MarkerId) -> Result<Option<Marker>, StoreError> {
        SqliteStore::get_marker(self, id)
    }

    fn compare_and_swap_marker(
        &mut self,
        m: &Marker,
        expected_revision: u64,
        expected_generation: u64,
    ) -> Result<(), StoreError> {
        SqliteStore::cas_update_marker(self, m, expected_revision, expected_generation)
    }

    fn append_mailbox(&mut self, entry: &MailboxEntry) -> Result<u64, StoreError> {
        SqliteStore::append_mailbox(self, entry)
    }

    fn unprocessed_mailbox(&self, marker: MarkerId) -> Result<Vec<MailboxEntry>, StoreError> {
        SqliteStore::unprocessed_mailbox(self, marker)
    }

    fn record_transition(&mut self, entry: TransitionRecord) -> Result<(), StoreError> {
        let c = self.lock()?;
        let tx = c.unchecked_transaction().map_err(db_err)?;
        SqliteStore::record_transition_tx(&tx, &entry)?;
        tx.commit().map_err(db_err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mace_core::time::Timestamp;

    fn sample_marker() -> Marker {
        Marker {
            marker_id: MarkerId::new(),
            objective_anchor: ObjectiveAnchor {
                source_kind: "test".into(),
                source_ref: "ref".into(),
                revision: "1".into(),
                content_digest: format!("sha256:{}", "0".repeat(64)),
                acceptance_refs: vec![],
            },
            policy_ref: "policy".into(),
            status: MarkerStatus::Unowned,
            current_generation: 0,
            bearer_execution_id: None,
            current_term_id: None,
            term_seq: 0,
            consecutive_terms: 0,
            lease_state: LeaseState::None,
            term_budget: TermBudget {
                soft_deadline_secs: 1,
                hard_deadline_secs: 2,
                max_consecutive_terms: 1,
                total_budget_secs: 3,
                total_term_budget: 1,
            },
            active_transfer_id: None,
            committed_transfer_id: None,
            revision: 0,
        }
    }

    fn sample_delivery(marker_id: MarkerId) -> Delivery {
        Delivery {
            delivery_id: DeliveryId::new(),
            marker_id,
            execution_id: ExecutionId::new(),
            expected_generation: 0,
            address: mace_core::delivery::DeliveryAddress::Marker,
            mode: mace_core::delivery::DeliveryMode::Normal,
            payload_ref: "test/task".into(),
            payload_digest: format!("sha256:{}", "0".repeat(64)),
            state: mace_core::types::DeliveryState::Pending,
            attempt: 0,
            originator: None,
            reply_to: None,
            result_ref: None,
            result_digest: None,
        }
    }

    #[test]
    fn create_delivery_is_atomic_and_replay_safe() {
        let store = SqliteStore::in_memory().unwrap();
        let m = sample_marker();
        store.insert_marker(&m).unwrap();
        let d = sample_delivery(m.marker_id);
        let steps = [
            (DeliveryEvent::DispatchPersisted, Some("test")),
            (DeliveryEvent::HostDurableReceipt, Some("test")),
        ];
        match store.create_delivery(&d, &steps).unwrap() {
            DeliveryCreate::Created(rec) => {
                assert_eq!(rec.state, mace_core::types::DeliveryState::HostAccepted)
            }
            DeliveryCreate::Existing(_) => panic!("first insert must create"),
        }
        // Replay with a fresh Pending record must not regress the stored
        // state (concurrent/replayed submit safety).
        match store.create_delivery(&d, &steps).unwrap() {
            DeliveryCreate::Existing(rec) => {
                assert_eq!(rec.state, mace_core::types::DeliveryState::HostAccepted)
            }
            DeliveryCreate::Created(_) => panic!("replay must not recreate"),
        }
    }

    #[test]
    fn create_delivery_rejects_same_id_different_content() {
        let store = SqliteStore::in_memory().unwrap();
        let m = sample_marker();
        store.insert_marker(&m).unwrap();
        let d = sample_delivery(m.marker_id);
        store
            .create_delivery(&d, &[(DeliveryEvent::DispatchPersisted, None)])
            .unwrap();
        // Same delivery_id with different immutable content is an
        // integrity violation (F-26), never a silent replay.
        let mut different = d.clone();
        different.payload_digest = format!("sha256:{}", "1".repeat(64));
        assert!(matches!(
            store.create_delivery(&different, &[(DeliveryEvent::DispatchPersisted, None)]),
            Err(StoreError::ConstraintViolation(_))
        ));
        // Identical content still replays to the recorded state.
        match store
            .create_delivery(&d, &[(DeliveryEvent::DispatchPersisted, None)])
            .unwrap()
        {
            DeliveryCreate::Existing(rec) => {
                assert_eq!(rec.state, mace_core::types::DeliveryState::Dispatching)
            }
            DeliveryCreate::Created(_) => panic!("identical replay must not recreate"),
        }
    }

    #[test]
    fn apply_delivery_event_is_atomic_with_audit() {
        let store = SqliteStore::in_memory().unwrap();
        let m = sample_marker();
        store.insert_marker(&m).unwrap();
        let d = sample_delivery(m.marker_id);
        store
            .create_delivery(&d, &[(DeliveryEvent::DispatchPersisted, None)])
            .unwrap();
        let (id, state) = store
            .apply_delivery_event(
                d.delivery_id,
                &DeliveryEvent::HostDurableReceipt,
                Some("test"),
                None,
                None,
            )
            .unwrap();
        assert_eq!(id, d.delivery_id);
        assert_eq!(state, mace_core::types::DeliveryState::HostAccepted);
        // Illegal transition from the new state is rejected and the
        // record is unchanged.
        assert!(matches!(
            store.apply_delivery_event(
                d.delivery_id,
                &DeliveryEvent::DispatchPersisted,
                None,
                None,
                None,
            ),
            Err(StoreError::ConstraintViolation(_))
        ));
        assert_eq!(
            store.get_delivery(d.delivery_id).unwrap().unwrap().state,
            mace_core::types::DeliveryState::HostAccepted
        );
    }

    #[test]
    fn marker_roundtrip_and_cas() {
        let store = SqliteStore::in_memory().unwrap();
        let m = sample_marker();
        store.insert_marker(&m).unwrap();
        let got = store.get_marker(m.marker_id).unwrap().unwrap();
        assert_eq!(got.marker_id, m.marker_id);
        assert_eq!(got.status, MarkerStatus::Unowned);

        // Stale CAS rejected.
        let mut m2 = got.clone();
        m2.status = MarkerStatus::Closed;
        m2.revision += 1;
        assert!(matches!(
            store.cas_update_marker(&m2, 999, 0),
            Err(StoreError::CasConflict { .. }) | Err(StoreError::NotFound)
        ));

        // Correct CAS succeeds.
        let mut m3 = got.clone();
        m3.status = MarkerStatus::Blocked;
        m3.revision += 1;
        store.cas_update_marker(&m3, 0, 0).unwrap();
        assert_eq!(
            store.get_marker(m.marker_id).unwrap().unwrap().status,
            MarkerStatus::Blocked
        );
    }

    #[test]
    fn mailbox_sequence_is_contiguous() {
        let store = SqliteStore::in_memory().unwrap();
        let marker = MarkerId::new();
        let participant = ParticipantId::new();
        for _ in 0..3 {
            let e = MailboxEntry {
                message_id: MessageId::new(),
                marker_id: marker,
                sender_participant_id: participant,
                source_event_id: None,
                kind: MailboxKind::Marker,
                native_payload_ref: "ref".into(),
                reply_to: None,
                mailbox_sequence: 0,
                created_at: Timestamp(0),
                delivered_generation: None,
                processed: false,
            };
            store.append_mailbox(&e).unwrap();
        }
        let entries = store.unprocessed_mailbox(marker).unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].mailbox_sequence, 1);
        assert_eq!(entries[2].mailbox_sequence, 3);
    }

    #[test]
    fn mailbox_delivery_stamp_covers_unprocessed_only() {
        let store = SqliteStore::in_memory().unwrap();
        let marker = MarkerId::new();
        let other = MarkerId::new();
        let participant = ParticipantId::new();
        let entry = |marker: MarkerId| MailboxEntry {
            message_id: MessageId::new(),
            marker_id: marker,
            sender_participant_id: participant,
            source_event_id: None,
            kind: MailboxKind::Marker,
            native_payload_ref: "ref".into(),
            reply_to: None,
            mailbox_sequence: 0,
            created_at: Timestamp(0),
            delivered_generation: None,
            processed: false,
        };
        let pending = entry(marker);
        let done = entry(marker);
        let foreign = entry(other);
        store.append_mailbox(&pending).unwrap();
        store.append_mailbox(&done).unwrap();
        store.append_mailbox(&foreign).unwrap();
        store.mark_mailbox_processed(done.message_id).unwrap();

        // Only this marker's unprocessed entries are stamped; processed
        // history and other markers are untouched.
        assert_eq!(store.stamp_mailbox_delivery(marker, 2).unwrap(), 1);
        let entries = store.unprocessed_mailbox(marker).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].delivered_generation, Some(2));
        // The other marker's unprocessed entry is not stamped.
        let foreign_entries = store.unprocessed_mailbox(other).unwrap();
        assert_eq!(foreign_entries.len(), 1);
        assert_eq!(foreign_entries[0].delivered_generation, None);
        // Re-stamping the same generation is a no-op.
        assert_eq!(store.stamp_mailbox_delivery(marker, 2).unwrap(), 0);
        // A later bearer generation restamps the still-unprocessed entry.
        assert_eq!(store.stamp_mailbox_delivery(marker, 3).unwrap(), 1);
        assert_eq!(
            store.unprocessed_mailbox(marker).unwrap()[0].delivered_generation,
            Some(3)
        );
    }

    // ---------- events / stream ordering (TD 13) ----------

    fn sample_event(stream: StreamId, seq: u64) -> mace_protocol::types::EventEnvelope {
        mace_protocol::types::EventEnvelope {
            stream_id: stream,
            seq,
            event_id: EventId::new(),
            execution_id: None,
            kind: "test.event".into(),
            payload: Some(serde_json::json!({"n": seq})),
            payload_ref: None,
            payload_digest: None,
            observed_at: "2026-01-01T00:00:00Z".into(),
        }
    }

    #[test]
    fn event_append_dedups_replays_and_rejects_id_reuse() {
        let store = SqliteStore::in_memory().unwrap();
        let stream = StreamId::new();
        let e = sample_event(stream, 1);
        store.append_event(&e, "execution").unwrap();
        // At-least-once replay of the identical envelope is deduplicated.
        store.append_event(&e, "execution").unwrap();
        assert_eq!(store.read_events(stream, 0, 10).unwrap().len(), 1);

        // Same seq with a different event_id is an integrity violation.
        let mut other = sample_event(stream, 1);
        other.event_id = EventId::new();
        assert!(matches!(
            store.append_event(&other, "execution"),
            Err(StoreError::ConstraintViolation(_))
        ));
        // Same seq+event_id with different content is also a violation.
        let mut tampered = e.clone();
        tampered.payload = Some(serde_json::json!({"n": 999}));
        assert!(matches!(
            store.append_event(&tampered, "execution"),
            Err(StoreError::ConstraintViolation(_))
        ));
        // Same event_id at a different seq is a violation.
        let mut moved = sample_event(stream, 2);
        moved.event_id = e.event_id;
        assert!(matches!(
            store.append_event(&moved, "execution"),
            Err(StoreError::ConstraintViolation(_))
        ));
        assert_eq!(store.read_events(stream, 0, 10).unwrap().len(), 1);
    }

    #[test]
    fn contiguous_seq_stops_at_gap() {
        let store = SqliteStore::in_memory().unwrap();
        let stream = StreamId::new();
        assert_eq!(store.contiguous_seq(stream).unwrap(), 0);
        for seq in [1u64, 2, 4, 5] {
            store
                .append_event(&sample_event(stream, seq), "execution")
                .unwrap();
        }
        // Seqs 1,2 are contiguous; 3 is missing so 4,5 cannot be acked
        // past the gap (TD 13: 101/103 received, 102 missing -> ack 101).
        assert_eq!(store.contiguous_seq(stream).unwrap(), 2);
        store
            .append_event(&sample_event(stream, 3), "execution")
            .unwrap();
        assert_eq!(store.contiguous_seq(stream).unwrap(), 5);
        // latest_seq tracks the highest received seq regardless of gaps.
        let streams = store.list_streams().unwrap();
        assert_eq!(streams.len(), 1);
        assert_eq!(streams[0].2, 5);
    }

    #[test]
    fn session_binding_exclusivity() {
        let store = SqliteStore::in_memory().unwrap();
        let exec = ExecutionId::new();
        store
            .reserve_session(SessionBindingId::new(), "acp", "sess-1", exec, None, "t0")
            .unwrap();
        // Second reservation of same (namespace, ref) must conflict.
        assert!(matches!(
            store.reserve_session(SessionBindingId::new(), "acp", "sess-1", exec, None, "t1"),
            Err(StoreError::ConstraintViolation(_))
        ));
        // Different namespace is allowed.
        store
            .reserve_session(SessionBindingId::new(), "cli", "sess-1", exec, None, "t1")
            .unwrap();
    }

    #[test]
    fn sessions_for_participant_resolves_and_excludes_released() {
        let store = SqliteStore::in_memory().unwrap();
        let pid = ParticipantId::new();
        let other = ParticipantId::new();
        let mk_exec = |participant_id| Execution {
            execution_id: ExecutionId::new(),
            marker_id: MarkerId::new(),
            participant_id,
            target_id: TargetId::new(),
            native_ref: None,
            native_invocation_ref: None,
            initiated_generation: 0,
            state: ExecutionState::Running,
            connectivity: ConnectivityState::Connected,
            current_grant_id: None,
            last_observed_at: None,
        };
        let e1 = mk_exec(pid);
        let e2 = mk_exec(pid);
        let e_other = mk_exec(other);
        store.upsert_execution(&e1).unwrap();
        store.upsert_execution(&e2).unwrap();
        store.upsert_execution(&e_other).unwrap();

        let b1 = SessionBindingId::new();
        let b2 = SessionBindingId::new();
        let b_other = SessionBindingId::new();
        store
            .reserve_session(b1, "opencode", "ses-1", e1.execution_id, None, "t0")
            .unwrap();
        store
            .reserve_session(b2, "cli", "sess-2", e2.execution_id, None, "t1")
            .unwrap();
        store
            .reserve_session(b_other, "cli", "sess-3", e_other.execution_id, None, "t1")
            .unwrap();

        let found = store.sessions_for_participant(pid).unwrap();
        assert_eq!(found.len(), 2);
        assert!(
            found
                .iter()
                .any(|(id, ns, sr, _)| { *id == b1 && ns == "opencode" && sr == "ses-1" })
        );
        assert!(
            found
                .iter()
                .any(|(id, ns, sr, _)| { *id == b2 && ns == "cli" && sr == "sess-2" })
        );

        // Released bindings are excluded.
        store.release_session(b1).unwrap();
        let found = store.sessions_for_participant(pid).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0, b2);

        // Unknown participant resolves to empty.
        assert!(
            store
                .sessions_for_participant(ParticipantId::new())
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn reopen_persists_data() {
        let dir = std::env::temp_dir().join(format!("mace-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("authority.db");
        let m = sample_marker();
        {
            let store = SqliteStore::open(&path).unwrap();
            store.insert_marker(&m).unwrap();
        }
        {
            let store = SqliteStore::open(&path).unwrap();
            assert_eq!(
                store.get_marker(m.marker_id).unwrap().unwrap().status,
                MarkerStatus::Unowned
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn sample_grant(execution_id: ExecutionId, seq: u64) -> ExecutionGrant {
        ExecutionGrant {
            grant_id: GrantId::new(),
            execution_id,
            grant_seq: seq,
            permission_profile_ref: "perm".into(),
            workspace_scope_ref: "ws".into(),
            max_duration: mace_core::time::DurationMs(60_000),
            expires_at_mono: mace_core::time::MonoMillis(60_000),
            disconnect_policy: DisconnectPolicy::StopOnDisconnect,
            resource_budget: ResourceBudget {
                max_steps: Some(10),
                max_tokens: None,
                note: None,
            },
            revoked: false,
        }
    }

    #[test]
    fn grant_history_is_monotonic_and_revocable() {
        let store = SqliteStore::in_memory().unwrap();
        let exec = ExecutionId::new();
        let g1 = sample_grant(exec, 1);
        let g2 = sample_grant(exec, 2);
        store.record_grant(&g1).unwrap();
        store.record_grant(&g2).unwrap();

        // Non-increasing seq is rejected before hitting the UNIQUE index.
        assert!(matches!(
            store.record_grant(&sample_grant(exec, 1)),
            Err(StoreError::ConstraintViolation(_))
        ));
        assert!(matches!(
            store.record_grant(&sample_grant(exec, 0)),
            Err(StoreError::ConstraintViolation(_))
        ));
        // A recycled grant_id conflicts even with a fresh seq.
        let mut dup = sample_grant(exec, 3);
        dup.grant_id = g1.grant_id;
        assert!(matches!(
            store.record_grant(&dup),
            Err(StoreError::ConstraintViolation(_))
        ));
        // A failed append leaves history untouched.
        assert_eq!(store.grants_for_execution(exec).unwrap().len(), 2);

        let history = store.grants_for_execution(exec).unwrap();
        assert_eq!(history[0].grant_seq, 1);
        assert_eq!(history[1].grant_seq, 2);
        assert!(!history[0].revoked);

        store.revoke_grant(g1.grant_id).unwrap();
        let history = store.grants_for_execution(exec).unwrap();
        assert!(history[0].revoked);
        assert!(!history[1].revoked);
        // Revoke is idempotent; unknown ids are NotFound.
        store.revoke_grant(g1.grant_id).unwrap();
        assert!(matches!(
            store.revoke_grant(GrantId::new()),
            Err(StoreError::NotFound)
        ));
    }

    #[test]
    fn incompatible_database_is_rejected() {
        let dir = std::env::temp_dir().join(format!("mace-test-incompat-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();

        // Schema newer than this build supports.
        let newer = dir.join("newer.db");
        {
            let c = Connection::open(&newer).unwrap();
            c.execute_batch(
                "CREATE TABLE schema_meta (version INTEGER NOT NULL);
                 INSERT INTO schema_meta VALUES (999);",
            )
            .unwrap();
        }
        assert!(matches!(
            SqliteStore::open(&newer),
            Err(StoreError::Corrupt(_))
        ));

        // Mace tables present but no schema_meta: never silently adopt.
        let stray = dir.join("stray.db");
        {
            let c = Connection::open(&stray).unwrap();
            c.execute_batch("CREATE TABLE markers (marker_id TEXT PRIMARY KEY);")
                .unwrap();
        }
        assert!(matches!(
            SqliteStore::open(&stray),
            Err(StoreError::Corrupt(_))
        ));

        // schema_meta present but carrying no version row.
        let empty_meta = dir.join("empty-meta.db");
        {
            let c = Connection::open(&empty_meta).unwrap();
            c.execute_batch("CREATE TABLE schema_meta (version INTEGER NOT NULL);")
                .unwrap();
        }
        assert!(matches!(
            SqliteStore::open(&empty_meta),
            Err(StoreError::Corrupt(_))
        ));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn durability_pragmas_are_enforced() {
        let dir = std::env::temp_dir().join(format!("mace-test-pragma-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("authority.db");
        let store = SqliteStore::open(&path).unwrap();
        let c = store.lock().unwrap();
        let fk: i64 = c
            .query_row("PRAGMA foreign_keys", [], |r| r.get(0))
            .unwrap();
        let journal: String = c
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .unwrap();
        let sync: i64 = c.query_row("PRAGMA synchronous", [], |r| r.get(0)).unwrap();
        let busy: i64 = c
            .query_row("PRAGMA busy_timeout", [], |r| r.get(0))
            .unwrap();
        assert_eq!(fk, 1);
        assert_eq!(journal, "wal");
        assert_eq!(sync, 2); // FULL
        assert_eq!(busy, 5000);
        drop(c);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unwritable_location_is_rejected() {
        let dir = std::env::temp_dir().join(format!("mace-test-nowrite-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // Parent directory does not exist: open must fail, not create.
        let path = dir.join("nested").join("authority.db");
        assert!(matches!(
            SqliteStore::open(&path),
            Err(StoreError::Unavailable(_))
        ));
    }

    #[test]
    fn failed_delivery_create_leaves_no_partial_state() {
        let store = SqliteStore::in_memory().unwrap();
        let m = sample_marker();
        store.insert_marker(&m).unwrap();
        let d = sample_delivery(m.marker_id);
        // The third step is illegal from HostAccepted; the create must fail
        // atomically: no delivery row and no audit rows.
        let steps = [
            (DeliveryEvent::DispatchPersisted, Some("t")),
            (DeliveryEvent::HostDurableReceipt, Some("t")),
            (DeliveryEvent::DispatchPersisted, Some("t")),
        ];
        assert!(matches!(
            store.create_delivery(&d, &steps),
            Err(StoreError::ConstraintViolation(_))
        ));
        assert!(store.get_delivery(d.delivery_id).unwrap().is_none());
        let audit: i64 = {
            let c = store.lock().unwrap();
            c.query_row(
                "SELECT COUNT(*) FROM transition_log WHERE entity='delivery' AND entity_id=?1",
                params![d.delivery_id.to_string()],
                |r| r.get(0),
            )
            .unwrap()
        };
        assert_eq!(audit, 0);
    }

    #[test]
    fn concurrent_cas_has_single_winner() {
        let dir = std::env::temp_dir().join(format!("mace-test-cas-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("authority.db");
        let m = sample_marker();
        {
            let store = SqliteStore::open(&path).unwrap();
            store.insert_marker(&m).unwrap();
        }
        // Two independent connections race the same CAS preconditions;
        // SQLite serializes the writers and exactly one may commit.
        let store_a = std::sync::Arc::new(SqliteStore::open(&path).unwrap());
        let store_b = std::sync::Arc::new(SqliteStore::open(&path).unwrap());
        let mut handles = Vec::new();
        for i in 0..4u8 {
            let s = if i % 2 == 0 {
                store_a.clone()
            } else {
                store_b.clone()
            };
            let mut cand = m.clone();
            cand.status = if i % 2 == 0 {
                MarkerStatus::Blocked
            } else {
                MarkerStatus::Closed
            };
            cand.revision = 1;
            handles.push(std::thread::spawn(move || {
                s.cas_update_marker(&cand, 0, 0).is_ok()
            }));
        }
        let wins = handles
            .into_iter()
            .map(|h| h.join().unwrap())
            .filter(|w| *w)
            .count();
        assert_eq!(wins, 1);
        let final_marker = store_a.get_marker(m.marker_id).unwrap().unwrap();
        assert_eq!(final_marker.revision, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn session_reservation_survives_reopen_and_releases() {
        let dir = std::env::temp_dir().join(format!("mace-test-sess-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("authority.db");
        let exec = ExecutionId::new();
        let binding = SessionBindingId::new();
        {
            let store = SqliteStore::open(&path).unwrap();
            store
                .reserve_session(binding, "acp", "sess-x", exec, None, "t0")
                .unwrap();
        }
        {
            // Restart read-back: the reservation is still active.
            let store = SqliteStore::open(&path).unwrap();
            let active = store.active_session(exec).unwrap().unwrap();
            assert_eq!(active.0, binding);
            assert_eq!(active.1, "acp");
            assert_eq!(active.2, "sess-x");
            store.release_session(binding).unwrap();
            assert!(store.active_session(exec).unwrap().is_none());
            // Re-reservation of the same ref is allowed after release.
            store
                .reserve_session(SessionBindingId::new(), "acp", "sess-x", exec, None, "t1")
                .unwrap();
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn sample_evidence(marker_id: MarkerId) -> VerificationResult {
        VerificationResult {
            evidence_id: EvidenceId::new(),
            marker_id,
            objective_revision: "rev-1".into(),
            acceptance_ref: "ac:1".into(),
            artifact_ref: None,
            commit_oid: None,
            verification_run_id: format!("run-{}", uuid::Uuid::new_v4()),
            verifier_id: "verifier-1".into(),
            outcome: VerificationOutcome::Pass,
            summary_ref: "summary".into(),
            verified_at: Timestamp(100),
        }
    }

    #[test]
    fn evidence_record_is_idempotent_and_rejects_conflicts() {
        let store = SqliteStore::in_memory().unwrap();
        let m = sample_marker();
        store.insert_marker(&m).unwrap();
        let e = sample_evidence(m.marker_id);
        assert!(store.record_evidence(&e).unwrap());
        // Identical replay is idempotent.
        assert!(!store.record_evidence(&e).unwrap());

        // Same evidence id with different content is an integrity violation.
        let mut same_id = e.clone();
        same_id.outcome = VerificationOutcome::Fail;
        assert!(matches!(
            store.record_evidence(&same_id),
            Err(StoreError::ConstraintViolation(_))
        ));

        // Same run id with a different evidence id is also a violation.
        let mut same_run = sample_evidence(m.marker_id);
        same_run.verification_run_id = e.verification_run_id.clone();
        assert!(matches!(
            store.record_evidence(&same_run),
            Err(StoreError::ConstraintViolation(_))
        ));

        // A distinct run records normally and is visible to marker queries.
        let other = sample_evidence(m.marker_id);
        assert!(store.record_evidence(&other).unwrap());
        assert_eq!(store.list_evidence(m.marker_id).unwrap().len(), 2);
        assert!(store.list_evidence(MarkerId::new()).unwrap().is_empty());
    }

    #[test]
    fn verification_policy_roundtrips_per_marker() {
        let store = SqliteStore::in_memory().unwrap();
        let m = sample_marker();
        store.insert_marker(&m).unwrap();
        assert!(
            store
                .get_verification_policy(m.marker_id)
                .unwrap()
                .is_none()
        );
        let policy = VerificationPolicy {
            max_consecutive_failures: 3,
            verifiers: vec![mace_core::governance::VerificationVerifier {
                acceptance_ref: "ac:1".into(),
                verifier_id: "verifier-1".into(),
                artifact_ref: None,
                commit_oid: None,
            }],
        };
        store
            .upsert_verification_policy(m.marker_id, &policy)
            .unwrap();
        assert_eq!(
            store.get_verification_policy(m.marker_id).unwrap(),
            Some(policy)
        );
    }

    #[test]
    fn term_persists_inside_marker_cas_transaction() {
        let store = SqliteStore::in_memory().unwrap();
        let m = sample_marker();
        store.insert_marker(&m).unwrap();
        let term_id = TermId::new();
        let term = Term {
            term_id,
            marker_id: m.marker_id,
            term_seq: 1,
            bearer_execution_id: ExecutionId::new(),
            generation: 1,
            started_at: Timestamp(10),
            soft_deadline: Timestamp(610),
            hard_deadline: Timestamp(1810),
            budget: m.term_budget,
        };
        let mut next = m.clone();
        next.status = MarkerStatus::Active;
        next.current_term_id = Some(term_id);
        next.term_seq = 1;
        next.consecutive_terms = 1;
        next.revision = 1;
        store
            .cas_update_marker_with_term(&next, 0, 0, Some(&term))
            .unwrap();
        assert_eq!(store.get_term(term_id).unwrap(), Some(term.clone()));
        assert_eq!(store.list_terms(m.marker_id).unwrap(), vec![term]);
    }
}
