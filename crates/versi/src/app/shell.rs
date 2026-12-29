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
use crate::state::{AppState, ShellChange, ShellSetupState, ShellStatus, ShellWrite};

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

        let status_of = |shell_type: ShellType, result| match result {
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
        };
        let flags_count = setup.finish_check(request_seq, results, status_of);

        // Once set up, the first configured shell is the source of truth for the toggles.
        // Onboarding has no toggles and leaves the settings alone. While the files are being
        // written it is the other way around: they follow the settings.
        if let Some(enabled) = configured_flags
            && flags_count
            && !self.shell_writer.is_writing_for(kind)
            && matches!(self.state, AppState::Main(_))
        {
            let mut changed = false;
            for flag in manager.shell_flags() {
                let is_enabled = enabled.iter().any(|enabled| enabled == flag.flag);
                if self.settings.shell_flag(kind, flag) != is_enabled {
                    self.settings.set_shell_flag(kind, flag.key, is_enabled);
                    changed = true;
                }
            }
            if changed {
                self.save_settings();
            }
        }
    }

    /// Set the backend up in the shell.
    pub(super) fn handle_configure_shell(&mut self, shell_type: ShellType) -> Task<Message> {
        if !self
            .shell_setup_mut()
            .is_some_and(|setup| setup.start_configuring(shell_type))
        {
            return Task::none();
        }
        self.request_shell_write(ShellChange::Setup(shell_type))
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
        self.request_shell_write(ShellChange::Flags)
    }

    fn request_shell_write(&mut self, change: ShellChange) -> Task<Message> {
        let (backend, manager) = self.shell_backend();
        let write = ShellWrite {
            backend,
            manager,
            change,
        };
        if self.shell_writer.request(write) {
            self.start_current_shell_write()
        } else {
            Task::none()
        }
    }

    /// Start the write that is the writer's current one, if there is one, with the flags the
    /// settings have now.
    fn start_current_shell_write(&self) -> Task<Message> {
        let Some(write) = self.shell_writer.current() else {
            return Task::none();
        };
        let manager = write.manager.clone();
        let marker = manager.shell_config_marker();
        let flags = write.flags(&self.settings);

        match write.change {
            ShellChange::Flags => Task::perform(
                async move { update_flags(marker, &flags) },
                Message::ShellConfigWritten,
            ),
            ShellChange::Setup(shell_type) => {
                let label = write.backend.provider().display_name();
                Task::perform(
                    async move {
                        let init_command = manager.shell_init_command(shell_type);
                        set_up_shell(shell_type, marker, &flags, label, init_command.as_deref())
                    },
                    Message::ShellConfigWritten,
                )
            }
        }
    }

    /// Report how the current write ended, and start the next one.
    pub(super) fn handle_shell_config_written(
        &mut self,
        result: Result<(), AppError>,
    ) -> Task<Message> {
        let Some(written) = self.shell_writer.finish() else {
            return Task::none();
        };
        if let Err(error) = &result {
            log::error!("{error}");
        }
        if written.backend == self.backend_kind()
            && let Some(setup) = self.shell_setup_mut()
        {
            setup.finish_write(written.change, &result);
        }
        // A shell that could not be set up shows it itself, but not for long when a restart is
        // waiting for this write.
        if (written.change == ShellChange::Flags || self.app_update.awaits_restart())
            && let Err(error) = result
            && let AppState::Main(state) = &mut self.state
        {
            state.report_error(format!("{error}."));
        }
        self.start_current_shell_write()
    }
}

/// Bring the init line of every shell that is set up in line with `flags`.
fn update_flags(marker: &str, flags: &[(&str, bool)]) -> Result<(), AppError> {
    let mut result = Ok(());
    for shell in detect_shells() {
        let Some(config_path) = shell.config_file else {
            continue;
        };
        let updated = ShellConfig::load(config_path)
            .and_then(|mut config| config.update_flags(marker, flags));
        if let Err(error) = updated {
            result = Err(AppError::ShellConfigFailed {
                shell: shell.shell_type.name(),
                action: "options update",
                details: error.into(),
            });
        }
    }
    result
}

/// Add the init line to the shell's config file, or update its flags if it is already there.
fn set_up_shell(
    shell_type: ShellType,
    marker: &str,
    flags: &[(&str, bool)],
    label: &str,
    init_command: Option<&str>,
) -> Result<(), AppError> {
    let shell = shell_type.name();
    let failed = |action| {
        move |error: std::io::Error| AppError::ShellConfigFailed {
            shell,
            action,
            details: error.into(),
        }
    };

    let config_path =
        get_or_create_config_path(shell_type).ok_or(AppError::ShellConfigPathNotFound { shell })?;
    let mut config = ShellConfig::load(config_path).map_err(failed("load config"))?;
    let configured = config
        .configure(marker, flags, label, init_command)
        .map_err(failed("write config"))?;

    if configured {
        Ok(())
    } else {
        Err(AppError::ShellNotSupported { shell })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use versi_backend::DetectedBackend;

    use super::super::test_app;
    use super::*;
    use crate::message::InitResult;
    use crate::saver::BackgroundSaver;
    use crate::settings::AppSettings;
    use crate::state::{MainState, Page};
    use crate::test_fixtures::{main_state, today};

    impl Versi {
        /// The flags the settings have for the active backend.
        fn shell_flags(&self) -> Vec<(&'static str, bool)> {
            let (kind, manager) = self.shell_backend();
            manager
                .shell_flags()
                .iter()
                .map(|flag| (flag.flag, self.settings.shell_flag(kind, flag)))
                .collect()
        }

        /// The flags the running write was started with.
        fn written_flags(&self) -> Vec<(&'static str, bool)> {
            let write = self.shell_writer.current().expect("a write is running");
            write.flags(&self.settings)
        }
    }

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

    fn written(result: Result<(), AppError>) -> Message {
        Message::ShellConfigWritten(result)
    }

    fn toggled(enabled: bool) -> Message {
        Message::ShellFlagToggled("corepack_enabled", enabled)
    }

    fn write_failure() -> AppError {
        AppError::ShellConfigFailed {
            shell: "Bash",
            action: "options update",
            details: std::io::Error::other("read-only").into(),
        }
    }

    fn detected(kind: BackendKind) -> DetectedBackend {
        DetectedBackend {
            version: None,
            manager: kind.provider().default_manager(),
        }
    }

    /// The end of the detection that a backend switch starts.
    fn initialized(kind: BackendKind) -> Message {
        Message::Initialized(Box::new(InitResult {
            backend: Some((kind, detected(kind))),
            detected_backends: vec![BackendKind::Fnm, BackendKind::Nvm],
        }))
    }

    /// Checks the shells and finds Bash not set up.
    fn find_bash_unconfigured(app: &mut Versi) {
        let _ = app.check_shell_setup();
        let kind = app.backend_kind();
        let results = [(ShellType::Bash, VerificationResult::NotConfigured)];
        let _ = app.update(checked(kind, 1, &results));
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

        let failure = AppError::ShellNotSupported { shell: "Bash" };
        let _ = app.update(written(Err(failure.clone())));
        assert!(matches!(
            status_of(&mut app, ShellType::Zsh),
            ShellStatus::Configuring
        ));
        let _ = app.update(written(Ok(())));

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
        let _ = app.update(written(Ok(())));
        let failure = AppError::ShellNotSupported { shell: "Zsh" };
        let _ = app.update(written(Err(failure)));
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
        let _ = app.update(written(Ok(())));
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
        let _ = app.update(written(Ok(())));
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
            let _ = app.update(written(Ok(())));
        }

        app.state = AppState::Onboarding(Box::default());
        let _ = app.check_shell_setup();
        let results = [(ShellType::Bash, NotConfigured)];
        let _ = app.update(checked(BackendKind::Nvm, 1, &results));
        let _ = app.update(Message::ConfigureShell(ShellType::Bash));
        let failure = AppError::ShellNotSupported { shell: "Bash" };
        let _ = app.update(written(Err(failure)));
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
    }

    #[test]
    fn a_write_for_the_backend_used_before_a_switch_ends_before_the_next_one_starts() {
        let mut app = test_app();
        app.state = AppState::Main(Box::new(MainState::new(
            BackendKind::Nvm,
            detected(BackendKind::Nvm),
            vec![BackendKind::Fnm, BackendKind::Nvm],
            today(),
        )));
        find_bash_unconfigured(&mut app);
        let nvm_write = app.update(Message::ConfigureShell(ShellType::Bash));
        assert_eq!(nvm_write.units(), 1);

        let _ = app.update(Message::PreferredBackendChanged(BackendKind::Fnm));
        let _ = app.update(initialized(BackendKind::Fnm));
        find_bash_unconfigured(&mut app);
        let fnm_write = app.update(Message::ConfigureShell(ShellType::Bash));
        assert_eq!(fnm_write.units(), 0);

        let fnm_write = app.update(written(Ok(())));
        assert_eq!(fnm_write.units(), 1);
        assert!(matches!(
            status_of(&mut app, ShellType::Bash),
            ShellStatus::Configuring
        ));

        let _ = app.update(written(Ok(())));
        assert!(matches!(
            status_of(&mut app, ShellType::Bash),
            ShellStatus::Configured
        ));
    }

    #[test]
    fn a_shell_waiting_to_be_set_up_for_two_backends_is_set_up_for_both() {
        let mut app = test_app();
        find_bash_unconfigured(&mut app);
        let _ = app.update(toggled(true));
        let _ = app.update(Message::ConfigureShell(ShellType::Bash));
        let _ = app.update(initialized(BackendKind::Nvm));
        find_bash_unconfigured(&mut app);
        let _ = app.update(Message::ConfigureShell(ShellType::Bash));

        for units in [1, 1, 0] {
            assert!(matches!(
                status_of(&mut app, ShellType::Bash),
                ShellStatus::Configuring
            ));
            assert_eq!(app.update(written(Ok(()))).units(), units);
        }
        assert!(matches!(
            status_of(&mut app, ShellType::Bash),
            ShellStatus::Configured
        ));
    }

    #[test]
    fn a_check_does_not_undo_a_toggle_waiting_behind_a_write_for_another_backend() {
        let mut app = test_app();
        let _ = app.update(initialized(BackendKind::Nvm));
        find_bash_unconfigured(&mut app);
        let _ = app.update(Message::ConfigureShell(ShellType::Bash));

        let _ = app.update(initialized(BackendKind::Fnm));
        let _ = app.check_shell_setup();
        let _ = app.update(toggled(true));
        let flags = app.shell_flags();
        let before = [(
            ShellType::Bash,
            VerificationResult::Configured { flags: Vec::new() },
        )];
        let _ = app.update(checked(BackendKind::Fnm, 1, &before));
        assert_eq!(app.shell_flags(), flags);
    }

    #[test]
    fn a_waiting_write_starts_even_while_the_next_backend_is_being_detected() {
        let mut app = test_app();
        app.main_state_mut().detected_backends = vec![BackendKind::Fnm, BackendKind::Nvm];
        let _ = app.update(toggled(false));
        let _ = app.update(toggled(true));
        let flags = app.shell_flags();

        let _ = app.update(Message::PreferredBackendChanged(BackendKind::Nvm));
        assert!(matches!(app.state, AppState::Loading));
        assert_eq!(app.update(written(Ok(()))).units(), 1);
        assert_eq!(app.written_flags(), flags);
        assert_eq!(app.update(written(Ok(()))).units(), 0);
    }

    #[test]
    fn setting_a_shell_up_again_after_switching_back_joins_the_write_still_running() {
        let mut app = test_app();
        find_bash_unconfigured(&mut app);
        let _ = app.update(Message::ConfigureShell(ShellType::Bash));

        let _ = app.update(initialized(BackendKind::Nvm));
        let _ = app.update(initialized(BackendKind::Fnm));
        find_bash_unconfigured(&mut app);
        let _ = app.update(Message::ConfigureShell(ShellType::Bash));

        assert_eq!(app.update(written(Err(write_failure()))).units(), 0);
        assert!(matches!(
            status_of(&mut app, ShellType::Bash),
            ShellStatus::ConfigureFailed(_)
        ));
    }

    #[test]
    fn a_shell_set_up_during_the_first_check_after_switching_back_shows_the_outcome() {
        for result in [Ok(()), Err(write_failure())] {
            let mut app = test_app();
            find_bash_unconfigured(&mut app);
            let _ = app.update(Message::ConfigureShell(ShellType::Bash));

            let _ = app.update(initialized(BackendKind::Nvm));
            let _ = app.update(initialized(BackendKind::Fnm));
            let _ = app.update(Message::Navigate(Page::Settings));
            let _ = app.update(written(result.clone()));
            let before = [(ShellType::Bash, VerificationResult::NotConfigured)];
            let _ = app.update(checked(BackendKind::Fnm, 1, &before));

            let status = status_of(&mut app, ShellType::Bash);
            let shows_outcome = match &result {
                Ok(()) => matches!(status, ShellStatus::Configured),
                Err(_) => matches!(status, ShellStatus::ConfigureFailed(_)),
            };
            assert!(shows_outcome, "{result:?} shows as {status:?}");
        }
    }

    #[test]
    fn a_retry_counts_over_the_failure_before_it_when_a_check_spans_both() {
        for retry_ends_first in [false, true] {
            let mut app = test_app();
            find_bash_unconfigured(&mut app);
            let _ = app.check_shell_setup();
            let _ = app.update(Message::ConfigureShell(ShellType::Bash));
            let _ = app.update(written(Err(write_failure())));
            let _ = app.update(Message::ConfigureShell(ShellType::Bash));
            if retry_ends_first {
                let _ = app.update(written(Ok(())));
            }
            let before = [(ShellType::Bash, VerificationResult::NotConfigured)];
            let _ = app.update(checked(BackendKind::Fnm, 2, &before));

            let status = status_of(&mut app, ShellType::Bash);
            let shows_retry = if retry_ends_first {
                matches!(status, ShellStatus::Configured)
            } else {
                matches!(status, ShellStatus::Configuring)
            };
            assert!(shows_retry, "retry ended: {retry_ends_first}, {status:?}");
        }
    }

    #[test]
    fn a_failed_write_is_reported_and_does_not_hold_up_the_next() {
        let mut app = test_app();
        find_bash_unconfigured(&mut app);
        assert_eq!(app.update(toggled(true)).units(), 1);
        let setup = app.update(Message::ConfigureShell(ShellType::Bash));
        assert_eq!(setup.units(), 0);

        let setup = app.update(written(Err(write_failure())));
        assert_eq!(setup.units(), 1);
        assert_eq!(app.main_state().notices.len(), 1);

        let _ = app.update(written(Err(write_failure())));
        assert!(matches!(
            status_of(&mut app, ShellType::Bash),
            ShellStatus::ConfigureFailed(_)
        ));
        assert_eq!(app.update(toggled(false)).units(), 1);
    }

    #[test]
    fn flags_found_in_a_config_file_are_saved() {
        let mut app = test_app();
        let (saved, written) = mpsc::channel();
        app.settings_saver = BackgroundSaver::new(move |settings: &AppSettings| {
            let _ = saved.send(settings.clone());
        });
        let _ = app.check_shell_setup();
        let results = [(
            ShellType::Bash,
            VerificationResult::Configured {
                flags: vec!["--corepack-enabled".to_string()],
            },
        )];
        let _ = app.update(checked(BackendKind::Fnm, 1, &results));

        let flags = app.shell_flags();
        // Without the app nothing more can be saved, and the saver ends.
        drop(app);
        let mut restarted = test_app();
        restarted.settings = written.recv().expect("the settings are saved");
        assert_eq!(restarted.shell_flags(), flags);
    }

    /// A step of [`the_settings_and_the_config_files_agree_after_any_sequence_of_events`].
    #[derive(Debug, Clone, Copy)]
    enum Step {
        Toggle,
        SetUpZsh,
        EndWrite,
        StartCheck,
        EndCheck,
    }

    /// The config files as the writes of an app leave them, by the flags on their init lines.
    struct Files {
        bash: Vec<(&'static str, bool)>,
        zsh: Option<Vec<(&'static str, bool)>>,
        /// The running write, with the flags it started with.
        write: Option<(ShellChange, Vec<(&'static str, bool)>)>,
    }

    impl Files {
        fn track(&mut self, app: &Versi, started: &Task<Message>) {
            if started.units() == 0 {
                return;
            }
            assert!(self.write.is_none(), "two writes at a time");
            let change = app.shell_writer.current().expect("a write started").change;
            self.write = Some((change, app.written_flags()));
        }

        fn end_write(&mut self) -> bool {
            match self.write.take() {
                Some((ShellChange::Flags, flags)) => {
                    if let Some(zsh) = &mut self.zsh {
                        zsh.clone_from(&flags);
                    }
                    self.bash = flags;
                }
                Some((ShellChange::Setup(_), flags)) => self.zsh = Some(flags),
                None => return false,
            }
            true
        }

        fn read(&self) -> Vec<(ShellType, VerificationResult)> {
            let configured = |flags: &[(&str, bool)]| VerificationResult::Configured {
                flags: flags
                    .iter()
                    .filter(|(_, enabled)| *enabled)
                    .map(|(flag, _)| (*flag).to_string())
                    .collect(),
            };
            let zsh = self.zsh.as_deref();
            vec![
                (ShellType::Bash, configured(&self.bash)),
                (
                    ShellType::Zsh,
                    zsh.map_or(VerificationResult::NotConfigured, configured),
                ),
            ]
        }
    }

    #[test]
    fn the_settings_and_the_config_files_agree_after_any_sequence_of_events() {
        const STEPS: [Step; 5] = [
            Step::Toggle,
            Step::SetUpZsh,
            Step::EndWrite,
            Step::StartCheck,
            Step::EndCheck,
        ];
        const LENGTH: u32 = 6;

        let mut app = test_app();
        for sequence in 0..STEPS.len().pow(LENGTH) {
            let steps: Vec<Step> = (0..LENGTH)
                .map(|place| STEPS[sequence / STEPS.len().pow(place) % STEPS.len()])
                .collect();
            app.state = AppState::Main(Box::new(main_state()));
            app.settings = AppSettings::default();
            let mut files = Files {
                bash: app.shell_flags(),
                zsh: None,
                write: None,
            };
            let _ = app.check_shell_setup();
            let _ = app.update(checked(BackendKind::Fnm, 1, &files.read()));

            let mut enabled = false;
            let mut request_seq = 1;
            let mut read = None;
            for step in &steps {
                match step {
                    Step::Toggle => {
                        enabled = !app.shell_flags().contains(&("--corepack-enabled", true));
                        let started = app.update(toggled(enabled));
                        files.track(&app, &started);
                    }
                    Step::SetUpZsh => {
                        let started = app.update(Message::ConfigureShell(ShellType::Zsh));
                        files.track(&app, &started);
                    }
                    Step::EndWrite => {
                        if files.end_write() {
                            let started = app.update(written(Ok(())));
                            files.track(&app, &started);
                        }
                    }
                    Step::StartCheck => {
                        let _ = app.check_shell_setup();
                        request_seq += 1;
                        read = Some(files.read());
                    }
                    Step::EndCheck => {
                        if let Some(results) = read.take() {
                            let _ = app.update(checked(BackendKind::Fnm, request_seq, &results));
                        }
                    }
                }
            }
            while files.end_write() {
                let started = app.update(written(Ok(())));
                files.track(&app, &started);
            }

            let settings = app.shell_flags();
            assert!(
                settings.contains(&("--corepack-enabled", enabled)),
                "{steps:?}"
            );
            assert_eq!(files.bash, settings, "{steps:?}");
            assert!(files.zsh.is_none_or(|zsh| zsh == settings), "{steps:?}");
        }
    }

    #[test]
    fn toggles_during_a_write_are_written_once_it_has_ended() {
        let mut app = test_app();
        assert_eq!(app.update(toggled(true)).units(), 1);
        for enabled in [false, true, false] {
            assert_eq!(app.update(toggled(enabled)).units(), 0);
        }

        assert_eq!(app.update(written(Ok(()))).units(), 1);
        assert_eq!(app.written_flags(), app.shell_flags());
        assert_eq!(app.update(written(Ok(()))).units(), 0);
    }

    #[test]
    fn a_check_that_began_before_a_toggle_does_not_undo_it() {
        let mut app = test_app();
        let before = [(
            ShellType::Bash,
            VerificationResult::Configured { flags: Vec::new() },
        )];

        // The check ends while the flag is being written.
        let _ = app.check_shell_setup();
        let _ = app.update(toggled(true));
        let flags = app.shell_flags();
        let _ = app.update(checked(BackendKind::Fnm, 1, &before));
        assert_eq!(app.shell_flags(), flags);
        let _ = app.update(written(Ok(())));

        // The check ends after the flag was written.
        let _ = app.check_shell_setup();
        let _ = app.update(toggled(false));
        let _ = app.update(toggled(true));
        let _ = app.update(written(Ok(())));
        let _ = app.update(written(Ok(())));
        let _ = app.update(checked(BackendKind::Fnm, 2, &before));
        assert_eq!(app.shell_flags(), flags);
    }

    #[test]
    fn choosing_another_backend_in_onboarding_forgets_the_shells_of_the_first() {
        let mut app = test_app();
        app.state = AppState::Onboarding(Box::default());
        let _ = app.update(Message::OnboardingNext);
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
