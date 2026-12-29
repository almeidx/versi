//! First-run setup, shown when no backend is installed.

use iced::Task;

use crate::backend_kind::BackendKind;
use crate::error::AppError;
use crate::message::Message;
use crate::state::{AppState, OnboardingStep};

use super::Versi;
use super::async_helpers::{INSTALL_TIMEOUT, run_with_timeout};

impl Versi {
    /// Advance one step; past the last step, start the app with what was set up.
    pub(super) fn handle_onboarding_next(&mut self) -> Task<Message> {
        let AppState::Onboarding(state) = &mut self.state else {
            return Task::none();
        };
        if state.is_complete() {
            return self.reinitialize();
        }
        if state.advance(self.settings.preferred_backend) {
            self.enter_onboarding_step()
        } else {
            Task::none()
        }
    }

    fn enter_onboarding_step(&mut self) -> Task<Message> {
        match &self.state {
            AppState::Onboarding(state) if state.step() == OnboardingStep::ConfigureShell => {
                self.check_shell_setup()
            }
            _ => Task::none(),
        }
    }

    pub(super) fn handle_onboarding_select_backend(&mut self, kind: BackendKind) {
        if let AppState::Onboarding(state) = &mut self.state
            && state.choose_backend(kind, self.settings.preferred_backend)
        {
            self.settings.preferred_backend = Some(kind);
            self.save_settings();
        }
    }

    pub(super) fn handle_onboarding_confirm_install_backend(&mut self) -> Task<Message> {
        let AppState::Onboarding(state) = &mut self.state else {
            return Task::none();
        };
        if !state.start_install() {
            return Task::none();
        }
        let provider = self.backend_kind().provider();
        let client = self.http_client.clone();

        Task::perform(
            async move {
                run_with_timeout(
                    INSTALL_TIMEOUT,
                    "The installer",
                    provider.install_backend(&client),
                    |error| AppError::BackendInstallFailed {
                        backend: provider.name(),
                        details: error.into(),
                    },
                )
                .await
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
        if state.finish_install(result) {
            self.enter_onboarding_step()
        } else {
            Task::none()
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;
    use std::sync::{Arc, mpsc};
    use std::time::Duration;

    use iced::futures::StreamExt;
    use iced_runtime::Action;
    use versi_backend::ShellType;
    use versi_shell::VerificationResult;

    use super::super::test_app;
    use super::*;
    use crate::saver::BackgroundSaver;
    use crate::settings::AppSettings;
    use crate::state::{BackendInstall, OnboardingState, ShellChange};

    /// The install step, reached with `kind` chosen.
    fn app_at_install_step(kind: BackendKind) -> Versi {
        let mut app = test_app();
        app.state = AppState::Onboarding(Box::default());
        let _ = app.update(Message::OnboardingNext);
        let _ = app.update(Message::OnboardingSelectBackend(kind));
        let _ = app.update(Message::OnboardingNext);
        assert_eq!(onboarding(&app).step(), OnboardingStep::InstallBackend);
        app
    }

    fn start_installer(app: &mut Versi) {
        let _ = app.update(Message::OnboardingInstallBackend);
        let task = app.update(Message::OnboardingConfirmInstallBackend);
        assert_ne!(task.units(), 0, "the installer should start");
    }

    fn onboarding(app: &Versi) -> &OnboardingState {
        match &app.state {
            AppState::Onboarding(state) => state,
            other => panic!("expected Onboarding state, got {other:?}"),
        }
    }

    fn can_continue(app: &Versi) -> bool {
        onboarding(app).can_continue(app.settings.preferred_backend)
    }

    fn failure() -> AppError {
        AppError::BackendInstallFailed {
            backend: "fnm",
            details: std::io::Error::other("no network").into(),
        }
    }

    #[test]
    fn a_backend_has_to_be_chosen_and_is_remembered() {
        let mut app = test_app();
        let (save, saved) = mpsc::channel();
        app.settings_saver = BackgroundSaver::new(move |settings: &AppSettings| {
            let _ = save.send(settings.preferred_backend);
        });
        app.state = AppState::Onboarding(Box::default());
        let _ = app.update(Message::OnboardingNext);

        assert!(!can_continue(&app));
        let _ = app.update(Message::OnboardingNext);
        assert_eq!(onboarding(&app).step(), OnboardingStep::SelectBackend);

        let _ = app.update(Message::OnboardingSelectBackend(BackendKind::Nvm));
        assert!(can_continue(&app));
        // Dropping the app ends its saver, which saves what it was handed first.
        drop(app);
        assert_eq!(saved.recv(), Ok(Some(BackendKind::Nvm)));
    }

    #[test]
    fn shells_are_set_up_for_the_backend_that_was_installed() {
        let mut app = app_at_install_step(BackendKind::Fnm);
        start_installer(&mut app);

        let _ = app.update(Message::OnboardingBack);
        let _ = app.update(Message::OnboardingSelectBackend(BackendKind::Nvm));
        let check = app.update(Message::OnboardingBackendInstallResult(Ok(())));

        assert_eq!(
            (onboarding(&app).step(), app.backend_kind()),
            (OnboardingStep::ConfigureShell, BackendKind::Fnm)
        );
        assert_ne!(check.units(), 0, "the shells should be checked");

        let _ = app.update(Message::OnboardingBack);
        assert_eq!(onboarding(&app).step(), OnboardingStep::InstallBackend);
    }

    #[test]
    fn confirming_again_does_not_start_a_second_installer() {
        let mut app = app_at_install_step(BackendKind::Fnm);
        start_installer(&mut app);

        let _ = app.update(Message::OnboardingInstallBackend);
        let second = app.update(Message::OnboardingConfirmInstallBackend);

        assert_eq!(second.units(), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn an_installer_that_hangs_fails_and_can_be_retried() {
        // Accepts connections but never answers.
        let silent = TcpListener::bind("127.0.0.1:0").expect("bind to a free port");
        let address = silent.local_addr().expect("read the bound address");
        let proxy = reqwest::Proxy::all(format!("http://{address}")).expect("valid proxy URL");
        let mut app = app_at_install_step(BackendKind::Fnm);
        app.http_client = reqwest::Client::builder()
            .proxy(proxy)
            .build()
            .expect("build the HTTP client");

        let _ = app.update(Message::OnboardingInstallBackend);
        let installer = app.update(Message::OnboardingConfirmInstallBackend);
        let mut results = iced_runtime::task::into_stream(installer).expect("an installer");
        let result = tokio::time::timeout(Duration::from_hours(1), results.next()).await;
        let Ok(Some(Action::Output(result))) = result else {
            panic!("still installing after an hour");
        };
        let _ = app.update(result);

        assert!(matches!(
            onboarding(&app).install(),
            BackendInstall::Failed(AppError::Timeout { .. })
        ));
        let _ = app.update(Message::OnboardingBack);
        assert_eq!(onboarding(&app).step(), OnboardingStep::SelectBackend);
        let _ = app.update(Message::OnboardingNext);
        start_installer(&mut app);
    }

    #[test]
    fn a_stray_result_leaves_a_confirmation_open() {
        let mut app = app_at_install_step(BackendKind::Fnm);
        start_installer(&mut app);
        let _ = app.update(Message::OnboardingBackendInstallResult(Err(failure())));
        let _ = app.update(Message::OnboardingInstallBackend);

        let _ = app.update(Message::OnboardingBackendInstallResult(Ok(())));

        assert_eq!(onboarding(&app).step(), OnboardingStep::InstallBackend);
        assert!(matches!(
            onboarding(&app).install(),
            BackendInstall::Confirming { .. }
        ));
    }

    #[test]
    fn giving_up_on_a_retry_shows_the_failure_again() {
        for give_up in [
            &[Message::OnboardingCancelInstallBackend][..],
            &[Message::OnboardingBack, Message::OnboardingNext],
        ] {
            let mut app = app_at_install_step(BackendKind::Fnm);
            start_installer(&mut app);
            let _ = app.update(Message::OnboardingBackendInstallResult(Err(failure())));
            let _ = app.update(Message::OnboardingInstallBackend);

            for message in give_up {
                let _ = app.update(message.clone());
            }

            assert_eq!(onboarding(&app).step(), OnboardingStep::InstallBackend);
            assert!(matches!(
                onboarding(&app).install(),
                BackendInstall::Failed(error) if *error == failure()
            ));
            assert!(!can_continue(&app));
        }
    }

    #[test]
    fn a_failure_is_not_blamed_on_another_backend() {
        let mut app = app_at_install_step(BackendKind::Fnm);
        start_installer(&mut app);
        let _ = app.update(Message::OnboardingBackendInstallResult(Err(failure())));

        let _ = app.update(Message::OnboardingBack);
        let _ = app.update(Message::OnboardingSelectBackend(BackendKind::Fnm));
        let _ = app.update(Message::OnboardingNext);
        assert!(matches!(
            onboarding(&app).install(),
            BackendInstall::Failed(_)
        ));

        let _ = app.update(Message::OnboardingBack);
        let _ = app.update(Message::OnboardingSelectBackend(BackendKind::Nvm));
        let _ = app.update(Message::OnboardingNext);

        assert_eq!(onboarding(&app).step(), OnboardingStep::InstallBackend);
        assert!(matches!(onboarding(&app).install(), BackendInstall::Idle));
        assert!(can_continue(&app));
    }

    #[test]
    fn the_install_step_is_left_only_when_nothing_is_pending() {
        let leave = |app: &mut Versi| {
            let _ = app.update(Message::OnboardingNext);
            onboarding(app).step()
        };

        let mut app = app_at_install_step(BackendKind::Fnm);
        let _ = app.update(Message::OnboardingInstallBackend);
        assert_eq!(leave(&mut app), OnboardingStep::InstallBackend);
        let _ = app.update(Message::OnboardingConfirmInstallBackend);
        assert_eq!(leave(&mut app), OnboardingStep::InstallBackend);
        let _ = app.update(Message::OnboardingBackendInstallResult(Err(failure())));
        assert_eq!(leave(&mut app), OnboardingStep::InstallBackend);

        let mut app = app_at_install_step(BackendKind::Fnm);
        let check = app.update(Message::OnboardingNext);
        assert_eq!(onboarding(&app).step(), OnboardingStep::ConfigureShell);
        assert_ne!(check.units(), 0, "the shells should be checked");
    }

    /// The results of check `request_seq` for the chosen backend.
    fn shells_checked(
        app: &mut Versi,
        request_seq: u64,
        results: &[(ShellType, VerificationResult)],
    ) {
        let _ = app.update(Message::ShellSetupChecked {
            backend: app.backend_kind(),
            request_seq,
            results: results.to_vec(),
        });
        assert!(!onboarding(app).shells.is_checking());
    }

    fn shell_configured(app: &mut Versi, shell_type: ShellType, result: Result<(), AppError>) {
        let write = app.shell_writer.current().expect("a write is running");
        assert_eq!(write.change, ShellChange::Setup(shell_type));
        let _ = app.update(Message::ShellConfigWritten(result));
    }

    fn assert_cannot_finish(app: &mut Versi) {
        assert!(!can_continue(app));
        let _ = app.update(Message::OnboardingNext);
        assert_eq!(onboarding(app).step(), OnboardingStep::ConfigureShell);
    }

    fn assert_finishes(app: &mut Versi) {
        assert!(can_continue(app), "Finish should be enabled");
        let _ = app.update(Message::OnboardingNext);
        assert!(matches!(app.state, AppState::Loading));
    }

    #[test]
    fn setup_waits_for_a_shell_that_can_be_set_up() {
        let mut app = app_at_install_step(BackendKind::Nvm);
        let _ = app.update(Message::OnboardingNext);
        assert_cannot_finish(&mut app);

        let results = [
            (ShellType::Bash, VerificationResult::NotConfigured),
            (ShellType::Fish, VerificationResult::NotConfigured),
        ];
        shells_checked(&mut app, 1, &results);
        assert_cannot_finish(&mut app);

        let _ = app.update(Message::ConfigureShell(ShellType::Bash));
        shell_configured(&mut app, ShellType::Bash, Ok(()));

        // Finishing takes being on the last step too.
        let _ = app.update(Message::OnboardingBack);
        let _ = app.update(Message::OnboardingNext);
        assert_eq!(onboarding(&app).step(), OnboardingStep::ConfigureShell);
        assert_finishes(&mut app);
    }

    #[test]
    fn setup_waits_for_a_shell_without_a_readable_config_file() {
        let unreadable = VerificationResult::Error(Arc::new(std::io::Error::other("unreadable")));
        for result in [VerificationResult::ConfigFileNotFound, unreadable] {
            let mut app = app_at_install_step(BackendKind::Fnm);
            let _ = app.update(Message::OnboardingNext);
            shells_checked(&mut app, 1, &[(ShellType::Bash, result)]);

            assert_cannot_finish(&mut app);
        }
    }

    #[test]
    fn setup_finishes_when_no_shell_can_be_set_up() {
        for results in [
            &[][..],
            &[(ShellType::Fish, VerificationResult::NotConfigured)],
        ] {
            let mut app = app_at_install_step(BackendKind::Nvm);
            let _ = app.update(Message::OnboardingNext);
            shells_checked(&mut app, 1, results);

            assert_finishes(&mut app);
        }
    }

    #[test]
    fn setup_finishes_once_every_shell_failed_to_be_set_up() {
        let fail = |app: &mut Versi, shell_type: ShellType| {
            let _ = app.update(Message::ConfigureShell(shell_type));
            assert_cannot_finish(app);
            let error = AppError::ShellConfigFailed {
                shell: shell_type.name(),
                action: "write config",
                details: std::io::Error::other("read-only file system").into(),
            };
            shell_configured(app, shell_type, Err(error));
        };
        let mut app = app_at_install_step(BackendKind::Fnm);
        let _ = app.update(Message::OnboardingNext);
        let results = [
            (ShellType::Bash, VerificationResult::NotConfigured),
            (ShellType::Zsh, VerificationResult::NotConfigured),
        ];
        shells_checked(&mut app, 1, &results);

        fail(&mut app, ShellType::Bash);
        assert_cannot_finish(&mut app);
        fail(&mut app, ShellType::Zsh);
        // A retry is waited for.
        fail(&mut app, ShellType::Bash);
        assert_finishes(&mut app);
    }

    /// Leaves the shell step, chooses each of `kinds` in turn, and returns to it.
    fn choose_again(app: &mut Versi, kinds: &[BackendKind]) {
        let _ = app.update(Message::OnboardingBack);
        let _ = app.update(Message::OnboardingBack);
        for kind in kinds {
            let _ = app.update(Message::OnboardingSelectBackend(*kind));
        }
        let _ = app.update(Message::OnboardingNext);
        let _ = app.update(Message::OnboardingNext);
        assert_eq!(onboarding(app).step(), OnboardingStep::ConfigureShell);
    }

    #[test]
    fn shells_of_the_backend_chosen_before_do_not_allow_finishing() {
        for fnm_write_ends_during_the_check in [true, false] {
            let mut app = app_at_install_step(BackendKind::Fnm);
            let _ = app.update(Message::OnboardingNext);
            let results = [
                (
                    ShellType::Bash,
                    VerificationResult::FunctionalButNotInConfig,
                ),
                (ShellType::Zsh, VerificationResult::NotConfigured),
            ];
            shells_checked(&mut app, 1, &results);
            assert!(can_continue(&app));
            let _ = app.update(Message::ConfigureShell(ShellType::Zsh));
            // Entering the step again checks the shells again.
            let _ = app.update(Message::OnboardingBack);
            let _ = app.update(Message::OnboardingNext);

            choose_again(&mut app, &[BackendKind::Nvm]);
            assert_cannot_finish(&mut app);
            let _ = app.update(Message::ShellSetupChecked {
                backend: BackendKind::Fnm,
                request_seq: 2,
                results: Vec::new(),
            });
            if fnm_write_ends_during_the_check {
                shell_configured(&mut app, ShellType::Zsh, Ok(()));
            }
            assert_cannot_finish(&mut app);

            let results = [(ShellType::Zsh, VerificationResult::NotConfigured)];
            shells_checked(&mut app, 4, &results);
            if !fnm_write_ends_during_the_check {
                shell_configured(&mut app, ShellType::Zsh, Ok(()));
            }
            assert_cannot_finish(&mut app);
        }
    }

    #[test]
    fn a_check_from_before_another_backend_was_tried_stays_stale() {
        let mut app = app_at_install_step(BackendKind::Fnm);
        let _ = app.update(Message::OnboardingNext);
        choose_again(&mut app, &[BackendKind::Nvm, BackendKind::Fnm]);

        let _ = app.update(Message::ShellSetupChecked {
            backend: BackendKind::Fnm,
            request_seq: 1,
            results: Vec::new(),
        });

        assert!(onboarding(&app).shells.is_checking());
        assert_cannot_finish(&mut app);
    }
}
