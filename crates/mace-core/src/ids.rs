//! Strongly-typed identifiers. Each wraps a UUID v4 and serializes as the
//! canonical lowercase UUID string (Technical Design section 12).

use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;
use uuid::Uuid;

macro_rules! id_type {
    ($name:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
        )]
        #[serde(transparent)]
        pub struct $name(Uuid);

        impl $name {
            /// Generates a new random v4 identifier. Requires an [`IdGenerator`]
            /// boundary in deterministic contexts; this convenience constructor
            /// is for non-authoritative uses only.
            pub fn new() -> Self {
                Self(Uuid::new_v4())
            }

            pub fn from_uuid(uuid: Uuid) -> Self {
                Self(uuid)
            }

            pub fn as_uuid(&self) -> Uuid {
                self.0
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                fmt::Display::fmt(&self.0, f)
            }
        }

        impl FromStr for $name {
            type Err = uuid::Error;

            fn from_str(s: &str) -> Result<Self, Self::Err> {
                Uuid::parse_str(s).map(Self)
            }
        }
    };
}

id_type!(
    MarkerId,
    "Stable identifier of a Marker (INV-01 scope unit)."
);
id_type!(
    ParticipantId,
    "Logical participant identity; independent of executions."
);
id_type!(ExecutionId, "External execution binding identity.");
id_type!(
    TargetId,
    "Execution environment identity (not a physical machine).\n\nA Target may be an OS user, container or WSL instance; mutable IP/SSH aliases\nmust not be used as the identifier (TD section 7)."
);
id_type!(TermId, "Identifier of one bounded term of ownership.");
id_type!(LeaseId, "Technical exclusivity lease identity.");
id_type!(GrantId, "Finite execution grant identity.");
id_type!(DeliveryId, "Two-hop delivery identity.");
id_type!(MessageId, "Durable mailbox entry identity.");
id_type!(EventId, "Host event identity within a stream.");
id_type!(
    StreamId,
    "Per-execution (or host) durable event stream identity."
);
id_type!(OperationId, "Idempotent state-change operation identity.");
id_type!(InvocationId, "Native invocation identity (TD section 5.5).");
id_type!(TransferId, "Ownership transfer identity.");
id_type!(
    EvidenceId,
    "Verification evidence identity (TD section 7.7)."
);
id_type!(
    SessionBindingId,
    "Authority-side session binding record identity."
);
