use log::{debug, info};
use std::sync::Arc;

use iced::Task;

use versi_backend::{BackendDetection, BackendProvider};
use versi_shell::detect_shells;

use crate::backend_kind::BackendKind;
use crate::message::{InitResult, Message};
use crate::state::{AppState, BackendOption, MainState, OnboardingState, ShellConfigStatus};

use super::Versi;

impl Versi {
    pub(super) fn handle_initialized(&mut self, result: InitResult) -> Task<Message> {
        versi_core::auto_update::cleanup_old_app_bundle();

        let Some((backend_name, detection)) = result.backend else {
            info!("No backend found, entering onboarding flow");
            self.state = AppState::Onboarding(self.new_onboarding_state());
            return Task::none();
        };
        info!("Initialized with backend {backend_name}");

        if let Some(provider) = self.providers.get(&backend_name) {
            self.provider = provider.clone();
        }
        let backend = self.provider.create_manager(&detection);

        let mut main_state = MainState::new(backend, backend_name, detection);
        main_state.detected_backends = result.detected_backends;
        load_disk_cache_into_state(&mut main_state);
        self.state = AppState::Main(Box::new(main_state));

        Task::batch([
            self.load_installed_versions(),
            self.handle_fetch_remote_versions(),
            self.handle_fetch_release_schedule(),
            self.handle_fetch_version_metadata(),
            self.handle_fetch_security_advisories(),
            self.handle_check_for_app_update(),
            self.handle_check_for_backend_update(),
        ])
    }

    fn new_onboarding_state(&self) -> OnboardingState {
        let mut available_backends: Vec<_> = self
            .providers
            .iter()
            .map(|(&kind, provider)| BackendOption {
                kind,
                display_name: provider.display_name(),
                detected: false,
            })
            .collect();
        // `providers` is a `HashMap`: list the default backend first, then by name.
        available_backends
            .sort_by_key(|option| (option.kind != BackendKind::DEFAULT, option.kind.as_str()));

        let detected_shells = detect_shells()
            .into_iter()
            .map(|shell| ShellConfigStatus {
                shell_type: shell.shell_type,
                shell_name: shell.shell_type.name().to_string(),
                configured: false,
                supported: true,
                config_path: shell.config_file,
                configuring: false,
                error: None,
            })
            .collect();

        OnboardingState {
            detected_shells,
            available_backends,
            ..Default::default()
        }
    }
}

fn load_disk_cache_into_state(main_state: &mut MainState) {
    match crate::cache::DiskCache::load() {
        Ok(Some(disk_cache)) => {
            debug!(
                "Loaded disk cache from {:?} ({} versions, schedule={})",
                disk_cache.cached_at,
                disk_cache.remote_versions.len(),
                disk_cache.release_schedule.is_some()
            );
            if !disk_cache.remote_versions.is_empty() {
                main_state
                    .available_versions
                    .set_versions(disk_cache.remote_versions);
            }
            main_state.available_versions.schedule = disk_cache.release_schedule;
            main_state.available_versions.metadata = disk_cache.version_metadata.map(Arc::new);
            if let Some(advisories) = disk_cache.security_advisories {
                main_state
                    .available_versions
                    .set_security_advisories(Arc::new(advisories));
            }
        }
        Ok(None) => {}
        Err(error) => {
            log::warn!("Failed to load version cache from disk: {error}");
        }
    }
}

pub(super) async fn initialize(
    providers: Vec<Arc<dyn BackendProvider>>,
    preferred: Option<BackendKind>,
) -> InitResult {
    info!(
        "Initializing application with {} providers...",
        providers.len()
    );

    let detections = iced::futures::future::join_all(providers.iter().filter_map(|provider| {
        let kind = BackendKind::from_name(provider.name())?;
        Some(async move {
            let detection = provider.detect().await;
            info!(
                "{kind} detection: path={:?}, version={:?}",
                detection.path, detection.version
            );
            (kind, detection)
        })
    }))
    .await;

    InitResult {
        backend: choose_backend(&detections, preferred.unwrap_or(BackendKind::DEFAULT)).cloned(),
        detected_backends: detections
            .iter()
            .filter(|(_, detection)| detection.path.is_some())
            .map(|(kind, _)| *kind)
            .collect(),
    }
}

/// The preferred backend if it is installed, otherwise any installed one.
fn choose_backend(
    detections: &[(BackendKind, BackendDetection)],
    preferred: BackendKind,
) -> Option<&(BackendKind, BackendDetection)> {
    let mut installed = detections
        .iter()
        .filter(|(_, detection)| detection.path.is_some());
    installed
        .clone()
        .find(|(kind, _)| *kind == preferred)
        .or_else(|| installed.next())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use versi_backend::BackendDetection;

    use super::choose_backend;
    use crate::backend_kind::BackendKind;

    #[test]
    fn choose_backend_prefers_requested_backend_and_falls_back_to_an_installed_one() {
        let detection = |installed: bool| BackendDetection {
            path: installed.then(|| PathBuf::from("/usr/bin/backend")),
            ..Default::default()
        };
        let chosen = |fnm, nvm, preferred| {
            let detections = [
                (BackendKind::Fnm, detection(fnm)),
                (BackendKind::Nvm, detection(nvm)),
            ];
            choose_backend(&detections, preferred).map(|(kind, _)| *kind)
        };

        assert_eq!(chosen(true, true, BackendKind::Nvm), Some(BackendKind::Nvm));
        assert_eq!(
            chosen(true, false, BackendKind::Nvm),
            Some(BackendKind::Fnm)
        );
        assert_eq!(chosen(false, false, BackendKind::Fnm), None);
    }
}
