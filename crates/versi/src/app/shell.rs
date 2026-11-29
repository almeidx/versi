//! Shell integration: checking how the backend is set up in each shell, setting it up, and
//! keeping the flags of its init line in step with the settings. Settings and onboarding both
//! use it.

use std::sync::Arc;

use iced::Task;
use versi_backend::{ShellType, VersionManager};
use versi_shell::{
    ShellConfig, VerificationResult, detect_shells, get_or_create_config_path, verify_shell_config,
};

use crate::backend_kind::BackendKind;
use crate::error::AppError;
use crate::message::Message;
use crate::state::{AppState, ShellSetup, ShellSetupState, ShellStatus};

use super::Versi;

impl Versi {
    /// The backend to set up in shells: the active one, or during onboarding the chosen one
    /// where its installer puts it.
    fn shell_backend(&self) -> (BackendKind, Arc<dyn VersionManager>) {
        if let AppState::Main(state) = &self.state {
            (state.backend_kind, state.backend.clone())
        } else {
            let kind = self.backend_kind();
            (kind, kind.provider().default_manager())
        }
    }

    fn shell_setup_mut(&mut self) -> Option<&mut ShellSetupState> {
        match &mut self.state {
            AppState::Main(state) => Some(&mut state.shells),
            AppState::Onboarding(state) => Some(&mut state.shells),
            AppState::Loading => None,
        }
    }

    fn shell_mut(&mut self, shell_type: ShellType) -> Option<&mut ShellSetup> {
        self.shell_setup_mut()?
            .shells
            .iter_mut()
            .find(|shell| shell.shell_type == shell_type)
    }

    /// Every flag of the backend's init line, with whether the settings have it on.
    fn shell_flags(&self) -> Vec<(&'static str, bool)> {
        let (kind, manager) = self.shell_backend();
        manager
            .shell_flags()
            .iter()
            .map(|flag| (flag.flag, self.settings.shell_flag(kind, flag)))
            .collect()
    }

    pub(super) fn check_shell_setup(&mut self) -> Task<Message> {
        if let Some(setup) = self.shell_setup_mut() {
            setup.checking = true;
        }
        let (kind, manager) = self.shell_backend();
        let binary = kind.provider().name();
        let marker = manager.shell_config_marker();
        let flags: Vec<&str> = manager.shell_flags().iter().map(|flag| flag.flag).collect();

        Task::perform(
            async move {
                let mut results = Vec::new();
                for shell in detect_shells() {
                    let result =
                        verify_shell_config(shell.shell_type, marker, binary, &flags).await;
                    results.push((shell.shell_type, result));
                }
                results
            },
            Message::ShellSetupChecked,
        )
    }

    pub(super) fn handle_shell_setup_checked(
        &mut self,
        results: Vec<(ShellType, VerificationResult)>,
    ) {
        let (kind, manager) = self.shell_backend();
        let mut configured_flags = None;

        let shells = results
            .into_iter()
            .map(|(shell_type, result)| {
                let status = match result {
                    VerificationResult::Configured { flags } => {
                        configured_flags.get_or_insert(flags);
                        ShellStatus::Configured
                    }
                    VerificationResult::NotConfigured | VerificationResult::ConfigFileNotFound
                        if manager.shell_init_command(shell_type).is_none() =>
                    {
                        ShellStatus::Unsupported
                    }
                    VerificationResult::NotConfigured => ShellStatus::NotConfigured,
                    VerificationResult::ConfigFileNotFound => ShellStatus::NoConfigFile,
                    VerificationResult::FunctionalButNotInConfig => {
                        ShellStatus::FunctionalButNotInConfig
                    }
                    VerificationResult::Error(error) => {
                        log::warn!("Failed to read {} config: {error}", shell_type.name());
                        ShellStatus::CheckFailed
                    }
                };
                ShellSetup {
                    shell_type,
                    status,
                    configuring: false,
                }
            })
            .collect();

        // Once set up, the first configured shell is the source of truth for the toggles.
        // Onboarding has no toggles and leaves the settings alone.
        if let Some(enabled) = configured_flags
            && matches!(self.state, AppState::Main(_))
        {
            for flag in manager.shell_flags() {
                let is_enabled = enabled.iter().any(|enabled| enabled == flag.flag);
                self.settings.set_shell_flag(kind, flag.key, is_enabled);
            }
        }
        if let Some(setup) = self.shell_setup_mut() {
            setup.checking = false;
            setup.shells = shells;
        }
    }

    /// Add the backend's init line to the shell's config file, or update its flags if the
    /// line is already there.
    pub(super) fn handle_configure_shell(&mut self, shell_type: ShellType) -> Task<Message> {
        if let Some(shell) = self.shell_mut(shell_type) {
            shell.configuring = true;
        }
        let (kind, manager) = self.shell_backend();
        let label = kind.provider().display_name();
        let flags = self.shell_flags();

        Task::perform(
            async move {
                let shell = shell_type.name();
                let failed = |action| {
                    move |error: std::io::Error| AppError::ShellConfigFailed {
                        shell,
                        action,
                        details: error.into(),
                    }
                };

                let config_path = get_or_create_config_path(shell_type)
                    .ok_or(AppError::ShellConfigPathNotFound { shell })?;
                let mut config = ShellConfig::load(config_path).map_err(failed("load config"))?;
                let configured = config
                    .configure(
                        manager.shell_config_marker(),
                        &flags,
                        label,
                        manager.shell_init_command(shell_type).as_deref(),
                    )
                    .map_err(failed("write config"))?;

                if configured {
                    Ok(())
                } else {
                    Err(AppError::ShellNotSupported { shell })
                }
            },
            move |result| Message::ShellConfigured(shell_type, result),
        )
    }

    pub(super) fn handle_shell_configured(
        &mut self,
        shell_type: ShellType,
        result: Result<(), AppError>,
    ) {
        if let Err(error) = &result {
            log::error!("{error}");
        }
        if let Some(shell) = self.shell_mut(shell_type) {
            shell.configuring = false;
            shell.status = match result {
                Ok(()) => ShellStatus::Configured,
                Err(error) => ShellStatus::ConfigureFailed(error),
            };
        }
    }

    /// Turn a flag of the init line on or off, in the settings and in every shell that is
    /// already set up.
    pub(super) fn handle_shell_flag_toggled(
        &mut self,
        key: &'static str,
        enabled: bool,
    ) -> Task<Message> {
        let (kind, _) = self.shell_backend();
        self.settings.set_shell_flag(kind, key, enabled);
        self.save_settings();
        self.apply_shell_flags()
    }

    /// Bring the init line of every shell that is set up in line with the flags in the
    /// settings.
    pub(super) fn apply_shell_flags(&self) -> Task<Message> {
        let (_, manager) = self.shell_backend();
        let marker = manager.shell_config_marker();
        let flags = self.shell_flags();
        Task::perform(
            async move {
                let mut result = Ok(());
                for shell in detect_shells() {
                    let Some(config_path) = shell.config_file else {
                        continue;
                    };
                    let updated = ShellConfig::load(config_path)
                        .and_then(|mut config| config.update_flags(marker, &flags));
                    if let Err(error) = updated {
                        result = Err(AppError::ShellConfigFailed {
                            shell: shell.shell_type.name(),
                            action: "options update",
                            details: error.into(),
                        });
                    }
                }
                result
            },
            Message::ShellFlagsApplied,
        )
    }

    pub(super) fn handle_shell_flags_applied(&mut self, result: Result<(), AppError>) {
        if let Err(error) = result {
            log::error!("{error}");
            if let AppState::Main(state) = &mut self.state {
                state.report_error(format!("{error}."));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_app;
    use super::*;
    use crate::state::OnboardingState;

    fn status_of(app: &mut Versi, shell_type: ShellType) -> &ShellStatus {
        &app.shell_mut(shell_type).expect("shell is listed").status
    }

    #[test]
    fn shell_setup_checked_syncs_settings_from_first_configured_shell() {
        let mut app = test_app();
        let _ = app.check_shell_setup();

        app.handle_shell_setup_checked(vec![
            (ShellType::Fish, VerificationResult::NotConfigured),
            (
                ShellType::Bash,
                VerificationResult::Configured {
                    flags: vec!["--resolve-engines".to_string()],
                },
            ),
            (
                ShellType::Zsh,
                VerificationResult::Configured {
                    flags: vec!["--use-on-cd".to_string(), "--corepack-enabled".to_string()],
                },
            ),
        ]);

        assert_eq!(
            app.shell_flags(),
            [
                ("--use-on-cd", false),
                ("--resolve-engines", true),
                ("--corepack-enabled", false),
            ]
        );
        assert!(!app.main_state().shells.checking);
        assert!(matches!(
            status_of(&mut app, ShellType::Fish),
            ShellStatus::NotConfigured
        ));
        assert!(matches!(
            status_of(&mut app, ShellType::Zsh),
            ShellStatus::Configured
        ));
    }

    #[test]
    fn onboarding_reports_shells_the_chosen_backend_cannot_be_set_up_in() {
        let mut app = test_app();
        app.state = AppState::Onboarding(OnboardingState::default());
        app.settings.preferred_backend = Some(BackendKind::Nvm);

        app.handle_shell_setup_checked(vec![
            (ShellType::Bash, VerificationResult::NotConfigured),
            (ShellType::Fish, VerificationResult::ConfigFileNotFound),
        ]);

        assert!(matches!(
            status_of(&mut app, ShellType::Bash),
            ShellStatus::NotConfigured
        ));
        assert!(matches!(
            status_of(&mut app, ShellType::Fish),
            ShellStatus::Unsupported
        ));
    }

    #[test]
    fn onboarding_keeps_the_chosen_flags_when_a_shell_is_already_set_up_differently() {
        let mut app = test_app();
        app.state = AppState::Onboarding(OnboardingState::default());
        let chosen = app.shell_flags();
        let opposite = chosen
            .iter()
            .filter(|(_, enabled)| !enabled)
            .map(|(flag, _)| (*flag).to_string())
            .collect();

        app.handle_shell_setup_checked(vec![(
            ShellType::Bash,
            VerificationResult::Configured { flags: opposite },
        )]);

        assert_eq!(app.shell_flags(), chosen);
    }

    #[test]
    fn shell_configured_updates_only_the_matching_shell() {
        let mut app = test_app();
        app.handle_shell_setup_checked(vec![
            (ShellType::Bash, VerificationResult::NotConfigured),
            (ShellType::Zsh, VerificationResult::NotConfigured),
        ]);
        let _ = app.handle_configure_shell(ShellType::Bash);
        let _ = app.handle_configure_shell(ShellType::Zsh);

        app.handle_shell_configured(ShellType::Zsh, Ok(()));
        app.handle_shell_configured(ShellType::Fish, Ok(()));
        let failure = AppError::ShellNotSupported { shell: "Bash" };
        app.handle_shell_configured(ShellType::Bash, Err(failure.clone()));

        assert!(matches!(
            status_of(&mut app, ShellType::Zsh),
            ShellStatus::Configured
        ));
        assert!(matches!(
            status_of(&mut app, ShellType::Bash),
            ShellStatus::ConfigureFailed(error) if *error == failure
        ));
        assert!(
            app.main_state()
                .shells
                .shells
                .iter()
                .all(|s| !s.configuring)
        );
    }
}
