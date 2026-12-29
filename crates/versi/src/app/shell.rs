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
use crate::state::{AppState, ShellSetupState, ShellStatus};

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

    /// Every flag of the backend's init line, with whether the settings have it on.
    fn shell_flags(&self) -> Vec<(&'static str, bool)> {
        let (kind, manager) = self.shell_backend();
        manager
            .shell_flags()
            .iter()
            .map(|flag| (flag.flag, self.settings.shell_flag(kind, flag)))
            .collect()
    }

    /// Start checking the shells, superseding a check in flight.
    pub(super) fn check_shell_setup(&mut self) -> Task<Message> {
        let (kind, manager) = self.shell_backend();
        let Some(setup) = self.shell_setup_mut() else {
            return Task::none();
        };
        let binary = kind.provider().name();
        let marker = manager.shell_config_marker();
        let flags: Vec<&str> = manager.shell_flags().iter().map(|flag| flag.flag).collect();

        setup.start_check(|request_seq| {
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
                move |results| Message::ShellSetupChecked {
                    backend: kind,
                    request_seq,
                    results,
                },
            )
        })
    }

    pub(super) fn handle_shell_setup_checked(
        &mut self,
        backend: BackendKind,
        request_seq: u64,
        results: Vec<(ShellType, VerificationResult)>,
    ) {
        let (kind, manager) = self.shell_backend();
        if backend != kind {
            return;
        }
        let Some(setup) = self.shell_setup_mut() else {
            return;
        };
        let mut configured_flags = None;

        setup.finish_check(request_seq, results, |shell_type, result| match result {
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
            VerificationResult::FunctionalButNotInConfig => ShellStatus::FunctionalButNotInConfig,
            VerificationResult::Error(error) => {
                log::warn!("Failed to read {} config: {error}", shell_type.name());
                ShellStatus::CheckFailed
            }
        });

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
    }

    /// Add the backend's init line to the shell's config file, or update its flags if the
    /// line is already there.
    pub(super) fn handle_configure_shell(&mut self, shell_type: ShellType) -> Task<Message> {
        if !self
            .shell_setup_mut()
            .is_some_and(|setup| setup.start_configuring(shell_type))
        {
            return Task::none();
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
            move |result| Message::ShellConfigured {
                backend: kind,
                shell_type,
                result,
            },
        )
    }

    pub(super) fn handle_shell_configured(
        &mut self,
        backend: BackendKind,
        shell_type: ShellType,
        result: Result<(), AppError>,
    ) {
        if let Err(error) = &result {
            log::error!("{error}");
        }
        if backend == self.backend_kind()
            && let Some(setup) = self.shell_setup_mut()
        {
            setup.finish_configuring(shell_type, result);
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
    use crate::state::Page;

    fn status_of(app: &mut Versi, shell_type: ShellType) -> &ShellStatus {
        app.shell_setup_mut()
            .expect("the app has shells")
            .shells()
            .iter()
            .find(|shell| shell.shell_type == shell_type)
            .map(|shell| &shell.status)
            .expect("shell is listed")
    }

    fn checked(
        backend: BackendKind,
        request_seq: u64,
        results: &[(ShellType, VerificationResult)],
    ) -> Message {
        Message::ShellSetupChecked {
            backend,
            request_seq,
            results: results.to_vec(),
        }
    }

    fn configured(
        backend: BackendKind,
        shell_type: ShellType,
        result: Result<(), AppError>,
    ) -> Message {
        Message::ShellConfigured {
            backend,
            shell_type,
            result,
        }
    }

    #[test]
    fn shell_setup_checked_syncs_settings_from_first_configured_shell() {
        let mut app = test_app();
        let _ = app.check_shell_setup();

        let results = [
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
        ];
        let _ = app.update(checked(BackendKind::Fnm, 1, &results));

        assert_eq!(
            app.shell_flags(),
            [
                ("--use-on-cd", false),
                ("--resolve-engines", true),
                ("--corepack-enabled", false),
            ]
        );
        assert!(!app.main_state().shells.is_checking());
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
        app.state = AppState::Onboarding(Box::default());
        app.settings.preferred_backend = Some(BackendKind::Nvm);
        let _ = app.check_shell_setup();

        let results = [
            (ShellType::Bash, VerificationResult::NotConfigured),
            (ShellType::Fish, VerificationResult::ConfigFileNotFound),
        ];
        let _ = app.update(checked(BackendKind::Nvm, 1, &results));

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
        app.state = AppState::Onboarding(Box::default());
        let chosen = app.shell_flags();
        let opposite = chosen
            .iter()
            .filter(|(_, enabled)| !enabled)
            .map(|(flag, _)| (*flag).to_string())
            .collect();
        let _ = app.check_shell_setup();

        let results = [(
            ShellType::Bash,
            VerificationResult::Configured { flags: opposite },
        )];
        let _ = app.update(checked(BackendKind::Fnm, 1, &results));

        assert!(matches!(
            status_of(&mut app, ShellType::Bash),
            ShellStatus::Configured
        ));
        assert_eq!(app.shell_flags(), chosen);
    }

    #[test]
    fn shell_configured_updates_only_the_matching_shell() {
        let mut app = test_app();
        let _ = app.check_shell_setup();
        let results = [
            (ShellType::Bash, VerificationResult::NotConfigured),
            (ShellType::Zsh, VerificationResult::NotConfigured),
        ];
        let _ = app.update(checked(BackendKind::Fnm, 1, &results));
        let _ = app.handle_configure_shell(ShellType::Bash);
        let _ = app.handle_configure_shell(ShellType::Zsh);

        let _ = app.update(configured(BackendKind::Fnm, ShellType::Zsh, Ok(())));
        let _ = app.update(configured(BackendKind::Fnm, ShellType::Fish, Ok(())));
        let failure = AppError::ShellNotSupported { shell: "Bash" };
        let _ = app.update(configured(
            BackendKind::Fnm,
            ShellType::Bash,
            Err(failure.clone()),
        ));

        assert!(matches!(
            status_of(&mut app, ShellType::Zsh),
            ShellStatus::Configured
        ));
        assert!(matches!(
            status_of(&mut app, ShellType::Bash),
            ShellStatus::ConfigureFailed(error) if *error == failure
        ));
        assert_eq!(app.main_state().shells.shells().len(), 2);
    }

    #[test]
    fn an_older_check_changes_neither_the_shells_nor_the_settings() {
        let mut app = test_app();
        let _ = app.update(Message::Navigate(Page::Settings));
        let _ = app.update(Message::Navigate(Page::Versions));
        let _ = app.update(Message::Navigate(Page::Settings));
        let flags = app.shell_flags();
        let older = [(
            ShellType::Bash,
            VerificationResult::Configured {
                flags: vec!["--corepack-enabled".to_string()],
            },
        )];
        let newer = [(ShellType::Bash, VerificationResult::NotConfigured)];

        let _ = app.update(checked(BackendKind::Fnm, 1, &older));
        assert!(app.main_state().shells.is_checking());
        assert!(app.main_state().shells.shells().is_empty());
        assert_eq!(app.shell_flags(), flags);

        let _ = app.update(checked(BackendKind::Fnm, 2, &newer));
        let _ = app.update(checked(BackendKind::Fnm, 1, &older));
        assert!(!app.main_state().shells.is_checking());
        assert!(matches!(
            status_of(&mut app, ShellType::Bash),
            ShellStatus::NotConfigured
        ));
        assert_eq!(app.shell_flags(), flags);
    }

    #[test]
    fn a_shell_being_configured_is_not_reset_by_a_check_or_written_twice() {
        let mut app = test_app();
        let _ = app.check_shell_setup();
        let results = [
            (ShellType::Bash, VerificationResult::NotConfigured),
            (ShellType::Zsh, VerificationResult::NotConfigured),
        ];
        let _ = app.update(checked(BackendKind::Fnm, 1, &results));

        let write = app.update(Message::ConfigureShell(ShellType::Bash));
        assert_eq!(write.units(), 1);
        let _ = app.update(Message::Navigate(Page::Settings));
        let results = [
            (ShellType::Bash, VerificationResult::NotConfigured),
            (ShellType::Zsh, VerificationResult::FunctionalButNotInConfig),
        ];
        let _ = app.update(checked(BackendKind::Fnm, 2, &results));

        assert!(matches!(
            status_of(&mut app, ShellType::Bash),
            ShellStatus::Configuring
        ));
        assert!(matches!(
            status_of(&mut app, ShellType::Zsh),
            ShellStatus::FunctionalButNotInConfig
        ));
        let second_write = app.update(Message::ConfigureShell(ShellType::Bash));
        assert_eq!(second_write.units(), 0);
    }

    #[test]
    fn a_check_that_began_before_a_shell_was_configured_does_not_undo_it() {
        let mut app = test_app();
        let unconfigured = [
            (ShellType::Bash, VerificationResult::NotConfigured),
            (ShellType::Zsh, VerificationResult::NotConfigured),
        ];
        let _ = app.check_shell_setup();
        let _ = app.update(checked(BackendKind::Fnm, 1, &unconfigured));

        let _ = app.update(Message::ConfigureShell(ShellType::Bash));
        let _ = app.update(Message::ConfigureShell(ShellType::Zsh));
        let _ = app.update(Message::Navigate(Page::Settings));
        let _ = app.update(configured(BackendKind::Fnm, ShellType::Bash, Ok(())));
        let failure = AppError::ShellNotSupported { shell: "Zsh" };
        let _ = app.update(configured(BackendKind::Fnm, ShellType::Zsh, Err(failure)));
        let _ = app.update(checked(BackendKind::Fnm, 2, &unconfigured));

        assert!(matches!(
            status_of(&mut app, ShellType::Bash),
            ShellStatus::Configured
        ));
        assert!(matches!(
            status_of(&mut app, ShellType::Zsh),
            ShellStatus::ConfigureFailed(_)
        ));

        // A check that begins afterwards has read the files as they are now.
        let _ = app.check_shell_setup();
        let _ = app.update(checked(BackendKind::Fnm, 3, &unconfigured));
        assert!(matches!(
            status_of(&mut app, ShellType::Bash),
            ShellStatus::NotConfigured
        ));
    }

    #[test]
    fn a_newer_check_decides_about_a_shell_configured_during_the_check_it_superseded() {
        let mut app = test_app();
        let unconfigured = [(ShellType::Bash, VerificationResult::NotConfigured)];
        let _ = app.update(Message::Navigate(Page::Settings));
        let _ = app.update(checked(BackendKind::Fnm, 1, &unconfigured));

        let _ = app.update(Message::ConfigureShell(ShellType::Bash));
        let _ = app.update(Message::Navigate(Page::Settings));
        let _ = app.update(configured(BackendKind::Fnm, ShellType::Bash, Ok(())));
        let _ = app.update(Message::Navigate(Page::Settings));
        let _ = app.update(checked(BackendKind::Fnm, 3, &unconfigured));

        assert!(matches!(
            status_of(&mut app, ShellType::Bash),
            ShellStatus::NotConfigured
        ));
    }

    #[test]
    fn flags_read_from_a_shell_before_it_was_configured_stay_out_of_the_settings() {
        let mut app = test_app();
        let flags = app.shell_flags();
        let unreadable = VerificationResult::Error(Arc::new(std::io::Error::other("unreadable")));
        let _ = app.update(Message::Navigate(Page::Settings));
        let _ = app.update(checked(
            BackendKind::Fnm,
            1,
            &[(ShellType::Bash, unreadable)],
        ));

        let _ = app.update(Message::ConfigureShell(ShellType::Bash));
        let _ = app.update(Message::Navigate(Page::Settings));
        let _ = app.update(configured(BackendKind::Fnm, ShellType::Bash, Ok(())));
        let old_line = VerificationResult::Configured {
            flags: vec!["--corepack-enabled".to_string()],
        };
        let _ = app.update(checked(BackendKind::Fnm, 2, &[(ShellType::Bash, old_line)]));

        assert!(!app.main_state().shells.is_checking());
        assert_eq!(app.shell_flags(), flags);
    }

    #[test]
    fn only_a_listed_shell_that_is_not_set_up_but_could_be_is_configured() {
        use VerificationResult::{
            ConfigFileNotFound, Configured, Error, FunctionalButNotInConfig, NotConfigured,
        };
        let unreadable = Error(Arc::new(std::io::Error::other("unreadable")));
        let mut app = test_app();
        app.settings.preferred_backend = Some(BackendKind::Nvm);

        for (shell_type, result, writes) in [
            (ShellType::Bash, NotConfigured, 1),
            (ShellType::Bash, ConfigFileNotFound, 1),
            (ShellType::Bash, unreadable, 1),
            (ShellType::Bash, Configured { flags: Vec::new() }, 0),
            (ShellType::Bash, FunctionalButNotInConfig, 0),
            // nvm cannot be set up in fish.
            (ShellType::Fish, NotConfigured, 0),
        ] {
            app.state = AppState::Onboarding(Box::default());
            let _ = app.check_shell_setup();
            let _ = app.update(checked(BackendKind::Nvm, 1, &[(shell_type, result)]));

            let status = format!("{:?}", status_of(&mut app, shell_type));
            let write = app.update(Message::ConfigureShell(shell_type));
            assert_eq!(write.units(), writes, "{status}");
            let write = app.update(Message::ConfigureShell(ShellType::Zsh));
            assert_eq!(write.units(), 0, "Zsh is not listed");
        }

        app.state = AppState::Onboarding(Box::default());
        let _ = app.check_shell_setup();
        let results = [(ShellType::Bash, NotConfigured)];
        let _ = app.update(checked(BackendKind::Nvm, 1, &results));
        let _ = app.update(Message::ConfigureShell(ShellType::Bash));
        let failure = AppError::ShellNotSupported { shell: "Bash" };
        let _ = app.update(configured(BackendKind::Nvm, ShellType::Bash, Err(failure)));
        let retry = app.update(Message::ConfigureShell(ShellType::Bash));
        assert_eq!(retry.units(), 1);
    }

    #[test]
    fn results_for_the_backend_used_before_a_switch_are_ignored() {
        let mut app = test_app();
        let flags = app.shell_flags();
        let _ = app.check_shell_setup();

        let nvm_results = [(
            ShellType::Bash,
            VerificationResult::Configured { flags: Vec::new() },
        )];
        let _ = app.update(checked(BackendKind::Nvm, 1, &nvm_results));
        assert!(app.main_state().shells.is_checking());
        assert_eq!(app.shell_flags(), flags);

        let results = [(ShellType::Bash, VerificationResult::NotConfigured)];
        let _ = app.update(checked(BackendKind::Fnm, 1, &results));
        let _ = app.update(Message::ConfigureShell(ShellType::Bash));
        let _ = app.update(configured(BackendKind::Nvm, ShellType::Bash, Ok(())));
        assert!(matches!(
            status_of(&mut app, ShellType::Bash),
            ShellStatus::Configuring
        ));
    }

    #[test]
    fn choosing_another_backend_in_onboarding_forgets_the_shells_of_the_first() {
        let mut app = test_app();
        app.state = AppState::Onboarding(Box::default());
        let _ = app.update(Message::OnboardingSelectBackend(BackendKind::Fnm));
        let _ = app.check_shell_setup();
        let results = [(
            ShellType::Bash,
            VerificationResult::Configured { flags: Vec::new() },
        )];
        let _ = app.update(checked(BackendKind::Fnm, 1, &results));

        let _ = app.update(Message::OnboardingSelectBackend(BackendKind::Fnm));
        assert!(status_of(&mut app, ShellType::Bash).works());

        let _ = app.update(Message::OnboardingSelectBackend(BackendKind::Nvm));
        let _ = app.check_shell_setup();
        let setup = app.shell_setup_mut().expect("onboarding has shells");
        assert!(setup.is_checking());
        assert!(setup.shells().is_empty());
    }
}
