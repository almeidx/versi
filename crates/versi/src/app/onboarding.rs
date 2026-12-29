//! First-run setup, shown when no backend is installed.

use iced::Task;

use crate::backend_kind::BackendKind;
use crate::error::AppError;
use crate::message::Message;
use crate::state::{AppState, OnboardingStep, ShellSetupState};

use super::Versi;

impl Versi {
    /// Advance one step; past the last step, start the app with what was set up.
    pub(super) fn handle_onboarding_next(&mut self) -> Task<Message> {
        let AppState::Onboarding(state) = &mut self.state else {
            return Task::none();
        };
        state.confirming_unsafe_install = false;
        let Some(next) = state.step.next() else {
            return self.reinitialize();
        };
        state.step = next;
        self.enter_onboarding_step()
    }

    pub(super) fn handle_onboarding_back(&mut self) {
        if let AppState::Onboarding(state) = &mut self.state {
            state.confirming_unsafe_install = false;
            state.step = state.step.previous().unwrap_or(state.step);
        }
    }

    fn enter_onboarding_step(&mut self) -> Task<Message> {
        match &self.state {
            AppState::Onboarding(state) if state.step == OnboardingStep::ConfigureShell => {
                self.check_shell_setup()
            }
            _ => Task::none(),
        }
    }

    pub(super) fn handle_onboarding_select_backend(&mut self, kind: BackendKind) {
        if self.backend_kind() != kind
            && let AppState::Onboarding(state) = &mut self.state
        {
            // What is known about the shells is about the backend chosen before.
            state.shells = ShellSetupState::default();
        }
        self.settings.preferred_backend = Some(kind);
        self.save_settings();
    }

    pub(super) fn handle_onboarding_confirm_install_backend(&mut self) -> Task<Message> {
        let provider = self.backend_kind().provider();
        let client = self.http_client.clone();
        let AppState::Onboarding(state) = &mut self.state else {
            return Task::none();
        };
        state.backend_installing = true;
        state.confirming_unsafe_install = false;
        state.install_error = None;

        Task::perform(
            async move {
                provider.install_backend(&client).await.map_err(|error| {
                    AppError::BackendInstallFailed {
                        backend: provider.name(),
                        details: error.into(),
                    }
                })
            },
            Message::OnboardingBackendInstallResult,
        )
    }

    pub(super) fn handle_onboarding_backend_install_result(
        &mut self,
        result: Result<(), AppError>,
    ) -> Task<Message> {
        let AppState::Onboarding(state) = &mut self.state else {
            return Task::none();
        };
        state.backend_installing = false;
        state.confirming_unsafe_install = false;
        match result {
            Ok(()) => state.step = OnboardingStep::ConfigureShell,
            Err(error) => state.install_error = Some(error),
        }
        self.enter_onboarding_step()
    }
}
