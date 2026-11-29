//! Backend-independent remote metadata and application update logic:
//! - Node.js release schedule, version metadata, and security advisories.
//! - Versi and backend update discovery through GitHub releases.
//! - Self-update download, verification, and apply.
//! - Installer script download and small process helpers.

pub mod auto_update;
mod commands;
pub mod http;
mod install_script;
mod metadata;
mod schedule;
mod security;
mod update;

#[cfg(windows)]
pub use commands::run_installer_attempt;
pub use commands::{InstallerAttempt, InstallerAttemptError, get_cli_version};
pub use install_script::{InstallScriptError, download_github_install_script, temp_script_path};
pub use metadata::{MetadataError, VersionMeta, fetch_version_metadata};
pub use schedule::{ReleaseSchedule, ScheduleError, VersionSchedule, fetch_release_schedule};
pub use security::{
    CachedPreparedAdvisory, SecurityAdvisory, SecurityAdvisoryError, fetch_security_advisories,
};
pub use update::{
    AppUpdate, BackendUpdate, UpdateError, check_for_update, check_github_backend_update,
};
pub use versi_platform::HideWindow;
