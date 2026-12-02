//! Backend-independent remote metadata and application update logic:
//! - Node.js release schedule, version metadata, and security advisories.
//! - Versi and backend update discovery through GitHub releases.
//! - Self-update download, verification, and apply.
//! - Application identifiers and data paths.

pub mod auto_update;
pub mod http;
mod metadata;
mod paths;
mod schedule;
mod security;
mod update;

pub use http::FetchError;
pub use metadata::{IndexEntry, VersionMeta, fetch_release_index, fetch_version_metadata};
pub use paths::{
    APP_ID, AppPaths, AppPathsError, DESKTOP_ENTRY_FILENAME, LAUNCHAGENT_PLIST_FILENAME,
};
pub use schedule::{ReleaseSchedule, VersionSchedule, fetch_release_schedule};
pub use security::{CachedPreparedAdvisory, SecurityAdvisory, fetch_security_advisories};
pub use update::{
    AppUpdate, BackendUpdate, GITHUB_REPO, UPDATES_THROUGH_PACKAGE_MANAGER, UpdateDownload,
    check_for_update, check_github_backend_update,
};
