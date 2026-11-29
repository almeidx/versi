//! Shell detection and shell-config management for Versi.
//!
//! The crate is backend-agnostic: callers provide backend-specific markers and
//! init commands, while this crate handles shell discovery, config edits, and
//! verification flows.

mod config;
mod detect;
mod verify;

pub use config::ShellConfig;
pub use detect::{ShellInfo, ShellType, detect_shells, get_or_create_config_path};
pub use verify::{VerificationResult, verify_shell_config};
pub use versi_backend::ShellInitOptions;
