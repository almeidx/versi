//! Shell detection and shell-config management for Versi.
//!
//! The crate is backend-agnostic: callers provide backend-specific markers,
//! init commands and flags, while this crate handles shell discovery, config
//! edits, and verification flows.

mod config;
mod detect;
mod verify;

pub use config::ShellConfig;
pub use detect::{ShellInfo, detect_shells, get_or_create_config_path};
pub use verify::{VerificationResult, verify_shell_config};
