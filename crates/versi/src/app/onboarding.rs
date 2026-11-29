use iced::Task;

use crate::backend_kind::BackendKind;
use crate::error::AppError;
use crate::message::Message;
use crate::state::{AppState, OnboardingStep};
use versi_shell::ShellType;

use super::Versi;

impl Versi {
    pub(super) fn handle_onboarding_next(&mut self) -> Task<Message> {
        let supported: Vec<ShellType> = [ShellType::Bash, ShellType::Zsh, ShellType::Fish]
            .into_iter()
            .filter(|shell_type| self.can_configure_shell(*shell_type))
            .collect();
        if let AppState::Onboarding(state) = &mut self.state {
            for shell in &mut state.detected_shells {
                shell.supported = supported.contains(&shell.shell_type);
            }
            state.confirming_unsafe_install = false;
            state.step = match state.step {
                OnboardingStep::Welcome => {
                    if state.available_backends.len() > 1 {
                        OnboardingStep::SelectBackend
                    } else {
                        OnboardingStep::InstallBackend
                    }
                }
                OnboardingStep::SelectBackend => OnboardingStep::InstallBackend,
                OnboardingStep::InstallBackend => OnboardingStep::ConfigureShell,
                OnboardingStep::ConfigureShell => return self.handle_onboarding_complete(),
            };
        }
        Task::none()
    }

    pub(super) fn handle_onboarding_back(&mut self) {
        if let AppState::Onboarding(state) = &mut self.state {
            state.confirming_unsafe_install = false;
            state.step = match state.step {
                OnboardingStep::Welcome | OnboardingStep::SelectBackend => OnboardingStep::Welcome,
                OnboardingStep::InstallBackend => {
                    if state.available_backends.len() > 1 {
                        OnboardingStep::SelectBackend
                    } else {
                        OnboardingStep::Welcome
                    }
                }
                OnboardingStep::ConfigureShell => OnboardingStep::InstallBackend,
            };
        }
    }

    pub(super) fn handle_onboarding_select_backend(&mut self, kind: BackendKind) {
        if let AppState::Onboarding(state) = &mut self.state {
            state.selected_backend = Some(kind);
        }
        self.settings.preferred_backend = Some(kind);
        self.save_settings_with_log();

        if let Some(provider) = self.providers.get(&kind) {
            self.provider = provider.clone();
        }
    }

    pub(super) fn handle_onboarding_install_backend(&mut self) -> Task<Message> {
        if let AppState::Onboarding(state) = &mut self.state {
            state.confirming_unsafe_install = true;
        }
        Task::none()
    }

    pub(super) fn handle_onboarding_confirm_install_backend(&mut self) -> Task<Message> {
        let AppState::Onboarding(state) = &mut self.state else {
            return Task::none();
        };
        state.backend_installing = true;
        state.confirming_unsafe_install = false;
        state.install_error = None;

        let provider = self.provider.clone();
        Task::perform(
            async move {
                provider
                    .install_backend()
                    .await
                    .map_err(|error| AppError::BackendInstallFailed {
                        backend: provider.name(),
                        details: error.into(),
                    })
            },
            Message::OnboardingBackendInstallResult,
        )
    }

    pub(super) fn handle_onboarding_cancel_install_backend(&mut self) {
        if let AppState::Onboarding(state) = &mut self.state {
            state.confirming_unsafe_install = false;
        }
    }

    pub(super) fn handle_onboarding_backend_install_result(
        &mut self,
        result: Result<(), AppError>,
    ) -> Task<Message> {
        if let AppState::Onboarding(state) = &mut self.state {
            state.backend_installing = false;
            state.confirming_unsafe_install = false;
            match result {
                Ok(()) => state.step = OnboardingStep::ConfigureShell,
                Err(error) => state.install_error = Some(error),
            }
        }
        Task::none()
    }

    pub(super) fn handle_onboarding_configure_shell(
        &mut self,
        shell_type: ShellType,
    ) -> Task<Message> {
        let AppState::Onboarding(state) = &mut self.state else {
            return Task::none();
        };
        if let Some(shell) = state
            .detected_shells
            .iter_mut()
            .find(|shell| shell.shell_type == shell_type)
        {
            shell.configuring = true;
            shell.error = None;
        }
        self.configure_shell_task(shell_type, Message::OnboardingShellConfigResult)
    }

    /// The result carries no shell, so it goes to the first one being configured.
    pub(super) fn handle_onboarding_shell_config_result(&mut self, result: &Result<(), AppError>) {
        if let AppState::Onboarding(state) = &mut self.state
            && let Some(shell) = state
                .detected_shells
                .iter_mut()
                .find(|shell| shell.configuring)
        {
            shell.configuring = false;
            match result {
                Ok(()) => shell.configured = true,
                Err(error) => shell.error = Some(error.clone()),
            }
        }
    }

    pub(super) fn handle_onboarding_complete(&mut self) -> Task<Message> {
        self.build_init_task()
    }
}

#[cfg(test)]
mod tests {
    use versi_shell::ShellType;

    use super::super::{Versi, test_app};
    use crate::backend_kind::BackendKind;
    use crate::error::AppError;
    use crate::state::{
        AppState, BackendOption, OnboardingState, OnboardingStep, ShellConfigStatus,
    };

    fn onboarding_app(state: OnboardingState) -> Versi {
        let mut app = test_app();
        app.state = AppState::Onboarding(state);
        app
    }

    #[test]
    fn backend_selection_step_is_skipped_with_a_single_backend() {
        let app_with_backends = |kinds: &[BackendKind]| {
            onboarding_app(OnboardingState {
                available_backends: kinds
                    .iter()
                    .map(|&kind| BackendOption {
                        kind,
                        display_name: kind.as_str(),
                        detected: false,
                    })
                    .collect(),
                ..Default::default()
            })
        };

        let mut several = app_with_backends(&[BackendKind::Fnm, BackendKind::Nvm]);
        let _ = several.handle_onboarding_next();
        assert_eq!(
            several.onboarding_state().step,
            OnboardingStep::SelectBackend
        );
        let _ = several.handle_onboarding_next();
        assert_eq!(
            several.onboarding_state().step,
            OnboardingStep::InstallBackend
        );
        several.handle_onboarding_back();
        assert_eq!(
            several.onboarding_state().step,
            OnboardingStep::SelectBackend
        );

        let mut single = app_with_backends(&[BackendKind::Fnm]);
        let _ = single.handle_onboarding_next();
        assert_eq!(
            single.onboarding_state().step,
            OnboardingStep::InstallBackend
        );
        single.handle_onboarding_back();
        assert_eq!(single.onboarding_state().step, OnboardingStep::Welcome);
    }

    #[test]
    fn shell_config_result_applies_to_first_configuring_shell() {
        let shell = |shell_type: ShellType, configuring| ShellConfigStatus {
            shell_type,
            shell_name: shell_type.name().to_string(),
            configured: false,
            supported: true,
            config_path: None,
            configuring,
            error: None,
        };
        let mut app = onboarding_app(OnboardingState {
            detected_shells: vec![
                shell(ShellType::Bash, false),
                shell(ShellType::Zsh, true),
                shell(ShellType::Fish, true),
            ],
            ..Default::default()
        });

        app.handle_onboarding_shell_config_result(&Ok(()));
        let error = AppError::ShellNotSupported { shell: "Fish" };
        app.handle_onboarding_shell_config_result(&Err(error.clone()));

        let shells = &app.onboarding_state().detected_shells;
        assert!(!shells[0].configured);
        assert!(shells[1].configured && !shells[1].configuring);
        assert!(!shells[2].configured && !shells[2].configuring);
        assert_eq!(shells[2].error, Some(error));
    }
}
