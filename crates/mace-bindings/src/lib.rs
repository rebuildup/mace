//! Native bindings (TD section 5). `acp` is the provisional v0.0.1 local
//! binding; `claude_code` is candidate Native Binding A (M1-08 / #16) and
//! `opencode` will be candidate Binding B (M1-09 / #17). Candidate bindings
//! are not certified supported harnesses until the #8 Evidence Gate
//! sign-off (ADR-0011).

#![forbid(unsafe_code)]

pub mod acp;
mod advisory;
pub mod claude_code;
pub mod opencode;

pub use acp::{AcpBinding, AcpClient, AcpClientConfig, AcpError, AcpSession, PermissionPolicy};
pub use claude_code::{
    ClaudeCodeBinding, ClaudeCodeClient, ClaudeCodeConfig, ClaudeCodeError,
    TurnOutcome as ClaudeTurn,
};
pub use opencode::{
    OpenCodeAdvisoryConfig, OpenCodeAdvisoryRunner, OpenCodeBinding, OpenCodeClient,
    OpenCodeConfig, OpenCodeError, ServerAttach, TurnOutcome as OpenCodeTurn,
};
