use iced::Task;
use log::{debug, info};

use crate::backend_kind::BackendKind;
use crate::cache::CacheSnapshot;
use crate::message::{InitResult, Message};
use crate::state::{AppState, MainState, OnboardingState};

use super::Versi;

impl Versi {
    pub(super) fn handle_initialized(&mut self, result: InitResult) -> Task<Message> {
        let Some((kind, backend)) = result.backend else {
            info!("No backend found, entering onboarding flow");
            self.state = AppState::Onboarding(OnboardingState::default());
            self.refresh_derived();
            return Task::none();
        };
        info!("Initialized with backend {kind}");

        let today = chrono::Utc::now().date_naive();
        let mut main_state = MainState::new(kind, backend, result.detected_backends, today);
        match CacheSnapshot::load(&self.paths.version_cache_file()) {
            Ok(Some(snapshot)) => {
                debug!(
                    "Loaded disk cache ({} versions)",
                    snapshot.remote_versions.len()
                );
                main_state.available_versions.restore(snapshot);
            }
            Ok(None) => {}
            Err(error) => log::warn!("Failed to load version cache from disk: {error}"),
        }
        self.state = AppState::Main(Box::new(main_state));
        self.refresh_derived();

        Task::batch([
            self.load_installed_versions(),
            self.fetch_all_remote_data(),
            self.check_for_app_update(),
            self.check_for_backend_update(),
        ])
    }
}

/// Detect every backend and pick the one to use.
pub(super) async fn initialize(preferred: BackendKind) -> InitResult {
    let mut detected: Vec<_> =
        iced::futures::future::join_all(BackendKind::ALL.map(|kind| async move {
            let backend = kind.provider().detect().await;
            info!("{kind} detection: {backend:?}");
            Some((kind, backend?))
        }))
        .await
        .into_iter()
        .flatten()
        .collect();

    let detected_backends: Vec<BackendKind> = detected.iter().map(|(kind, _)| *kind).collect();
    let backend = choose_backend(&detected_backends, preferred)
        .and_then(|chosen| detected.iter().position(|(kind, _)| *kind == chosen))
        .map(|index| detected.swap_remove(index));

    InitResult {
        backend,
        detected_backends,
    }
}

/// The preferred backend if it is installed, otherwise any installed one.
fn choose_backend(detected: &[BackendKind], preferred: BackendKind) -> Option<BackendKind> {
    detected
        .contains(&preferred)
        .then_some(preferred)
        .or_else(|| detected.first().copied())
}

#[cfg(test)]
mod tests {
    use super::choose_backend;
    use crate::backend_kind::BackendKind::{Fnm, Nvm};

    #[test]
    fn choose_backend_prefers_requested_backend_and_falls_back_to_an_installed_one() {
        assert_eq!(choose_backend(&[Fnm, Nvm], Nvm), Some(Nvm));
        assert_eq!(choose_backend(&[Fnm], Nvm), Some(Fnm));
        assert_eq!(choose_backend(&[], Fnm), None);
    }
}
