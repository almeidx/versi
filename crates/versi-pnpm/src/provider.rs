use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;

use versi_backend::{BackendError, BackendProvider, DetectedBackend, VersionManager, cli_version};

use crate::backend::PnpmBackend;
use crate::detection::pnpm_home;

/// The first pnpm release with `pnpm runtime`.
const MIN_MAJOR: u32 = 11;

pub struct PnpmProvider;

/// The first of `backends` that has `pnpm runtime`. One too old for it counts as not installed,
/// and must not hide the one the installer put into pnpm's home.
async fn first_supported(
    backends: impl Iterator<Item = PnpmBackend> + Send,
) -> Option<DetectedBackend> {
    for backend in backends {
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

    async fn detect(&self) -> Option<DetectedBackend> {
        first_supported(PnpmBackend::find_all()).await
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

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    use super::{PnpmBackend, first_supported};

    #[tokio::test]
    async fn an_old_pnpm_on_path_does_not_hide_the_installed_one() {
        let home = tempfile::tempdir().expect("create pnpm home");
        let backends = ["9.15.0", "12.1.0"].map(|version| {
            let path = home.path().join(version);
            fs::write(&path, format!("#!/bin/sh\necho {version}\n")).expect("write mock pnpm");
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("make executable");
            PnpmBackend {
                path,
                home: home.path().to_path_buf(),
            }
        });

        let detected = first_supported(backends.into_iter()).await;

        let version = detected.and_then(|backend| backend.version);
        assert_eq!(version.as_deref(), Some("12.1.0"));
    }
}
