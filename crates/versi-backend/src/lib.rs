//! Backend abstraction layer for Versi.
//!
//! This crate defines the interfaces and shared data models that concrete
//! backend implementations (fnm, nvm, and pnpm) must implement.
//!
//! Public API groups:
//! - `BackendProvider`: identity, detection and installation of a backend.
//! - `VersionManager`: operational backend API (list/install/uninstall/default) and its shell
//!   integration.
//! - Shared types: versions, shells and shell-init flags.
//! - Process, environment and installer helpers shared by the backend implementations.

mod command;
mod env;
mod error;
mod install;
mod shell;
mod text;
mod traits;
mod types;

pub use command::{cli_version, combine_error_output, command_output_to_result};
pub use env::env_dir;
pub use error::BackendError;
pub use install::run_github_install_script;
pub use shell::{ShellFlag, ShellType};
pub use text::sanitize_terminal_text;
pub use traits::{BackendProvider, DetectedBackend, InstallProgress, VersionManager};
pub use types::{InstalledVersion, NodeVersion, RemoteVersion};
