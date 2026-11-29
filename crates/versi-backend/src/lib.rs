//! Backend abstraction layer for Versi.
//!
//! This crate defines the interfaces and shared data models that concrete
//! backend implementations (fnm, nvm, and pnpm) must implement.
//!
//! Public API groups:
//! - `BackendProvider`: detection, install, update checks, and manager creation.
//! - `VersionManager`: operational backend API (list/install/uninstall/default).
//! - Shared types: version models and grouping helpers used by the GUI layer.
//! - Process helpers shared by the backend implementations.

mod command;
mod error;
mod text;
mod traits;
mod types;

pub use command::{combine_error_output, command_output_to_result, run_github_install_script};
pub use error::BackendError;
pub use text::sanitize_terminal_text;
pub use traits::{
    BackendDetection, BackendProvider, InstallProgress, ManagerCapabilities, ShellInitOptions,
    VersionManager,
};
pub use types::{InstalledVersion, NodeVersion, RemoteVersion, VersionGroup};
pub use versi_core::BackendUpdate;
