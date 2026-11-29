//! Native bindings (TD section 5). v0.0.1 ships the provisional ACP local
//! binding; opencode/claude-code/codex bindings are v0.1.0 M1-08/09 scope.

#![forbid(unsafe_code)]

pub mod acp;

pub use acp::{AcpBinding, AcpClient, AcpClientConfig, AcpError, AcpSession, PermissionPolicy};
