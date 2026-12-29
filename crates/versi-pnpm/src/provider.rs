use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;

use versi_backend::{BackendError, BackendProvider, DetectedBackend, VersionManager, cli_version};

use crate::backend::PnpmBackend;
use crate::detection::pnpm_home;

/// The first pnpm release with `pnpm runtime`.
const MIN_MAJOR: u32 = 11;

pub struct PnpmProvider;

#[async_trait]
impl BackendProvider for PnpmProvider {
    fn name(&self) -> &'static str {
        "pnpm"
    }

    fn display_name(&self) -> &'static str {
        "pnpm"
    }

    fn release_repo(&self) -> &'static str {
        "pnpm/pnpm"
    }

    /// A pnpm too old for `pnpm runtime` counts as not installed, and must not hide the one the
    /// installer put into pnpm's home.
    async fn detect(&self) -> Option<DetectedBackend> {
        for backend in PnpmBackend::find_all() {
            let version = cli_version(&backend.path).await;
            let major = version
                .as_deref()
                .and_then(|version| version.split('.').next()?.parse::<u32>().ok());
            if major.is_none_or(|major| major >= MIN_MAJOR) {
                return Some(DetectedBackend {
                    version,
                    manager: Arc::new(backend),
                });
            }
            log::info!(
                "Ignoring pnpm {version:?} at {}: `pnpm runtime` needs pnpm {MIN_MAJOR} or later",
                backend.path.display()
            );
        }
        None
    }

    fn default_manager(&self) -> Arc<dyn VersionManager> {
        Arc::new(PnpmBackend {
            path: PathBuf::from("pnpm"),
            home: pnpm_home().unwrap_or_default(),
        })
    }

    /// The installer is published from its own repository, not the one with pnpm's releases.
    async fn install_backend(&self, client: &reqwest::Client) -> Result<(), BackendError> {
        versi_backend::run_github_install_script(client, "pnpm/get.pnpm.io", "install.sh").await
    }
}
