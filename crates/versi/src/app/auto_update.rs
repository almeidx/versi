//! Application self-update: download, apply, and restart.

use iced::Task;
use iced::futures::SinkExt;
use log::info;

use crate::error::AppError;
use crate::message::Message;
use crate::state::{AppState, AppUpdateState, Overlay, RestartBlocker};

use super::Versi;

impl Versi {
    pub(super) fn handle_start_app_update(&mut self) -> Task<Message> {
        let Some(download) = self.app_update.start() else {
            return Task::none();
        };
        let client = self.http_client.clone();
        let cache_dir = self.paths.cache_dir.clone();

        Task::stream(iced::stream::channel(
            32,
            move |mut sender: iced::futures::channel::mpsc::Sender<Message>| async move {
                let (tx, mut rx) = tokio::sync::mpsc::channel(32);

                // Extracting and applying block, so the update runs on its own task
                // to keep progress flowing.
                let update = tokio::spawn(async move {
                    versi_core::auto_update::download_and_apply(&client, &download, &cache_dir, tx)
                        .await
                });

                while let Some(progress) = rx.recv().await {
                    let _ = sender.send(Message::AppUpdateProgress(progress)).await;
                }

                let result = match update.await {
                    Ok(result) => {
                        result.map_err(|error| AppError::auto_update_failed("apply", error))
                    }
                    Err(error) => Err(AppError::auto_update_failed(
                        "task join",
                        format!("update task panicked: {error}"),
                    )),
                };
                let _ = sender
                    .send(Message::AppUpdateComplete(Box::new(result)))
                    .await;
            },
        ))
    }

    /// Asks for the restart, which [`Self::restart_when_idle`] carries out. Failures reported
    /// before the click were there to be read and do not hold it up.
    pub(super) fn handle_restart_app(&mut self) {
        if !matches!(self.app_update, AppUpdateState::ReadyToRestart(_)) {
            return;
        }
        self.app_update.request_restart();
        if let AppState::Main(state) = &mut self.state {
            state.notices.clear();
        }
    }

    /// The first thing a restart has to wait for, if there is any.
    pub(super) fn restart_blocker(&self) -> Option<RestartBlocker> {
        let AppState::Main(state) = &self.state else {
            return Some(RestartBlocker::Setup);
        };
        let operations = state.operation_queue.len();
        if operations > 0 {
            Some(RestartBlocker::Operations(operations))
        } else if self.shell_writer.current().is_some() {
            Some(RestartBlocker::ShellWrites)
        } else if matches!(state.overlay, Some(Overlay::Dialog(_))) {
            Some(RestartBlocker::Dialog)
        } else if !state.notices.is_empty() {
            Some(RestartBlocker::FailureReport)
        } else {
            None
        }
    }

    /// Starts the installed update if a restart was asked for and nothing holds it up. Returns
    /// whether to quit now. When the update cannot be started it stays ready, so the restart
    /// can be tried again.
    ///
    /// `blocker_before` is what held the restart up before the message just handled.
    #[must_use]
    pub(super) fn restart_when_idle(&mut self, blocker_before: Option<RestartBlocker>) -> bool {
        if !self.app_update.awaits_restart() {
            return false;
        }
        let blocker = self.restart_blocker();
        // The dialog covers "Cancel restart", so a click there only closes the dialog. Closing
        // it must never lead to the restart.
        if blocker_before == Some(RestartBlocker::Dialog)
            && matches!(
                blocker,
                None | Some(RestartBlocker::Setup | RestartBlocker::FailureReport)
            )
        {
            self.app_update.cancel_restart();
            return false;
        }
        if blocker.is_some() {
            return false;
        }
        info!("Restarting app for update");
        // The new process reads both files, and this one may exit before they are written.
        self.settings_saver.flush();
        self.cache_saver.flush();
        if let Err(error) = (self.restart_app)() {
            self.app_update.cancel_restart();
            if let AppState::Main(state) = &mut self.state {
                let error = AppError::auto_update_failed("restart", error);
                state.report_error(format!("{error}."));
            }
            return false;
        }
        self.app_update.launched();
        true
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::sync::atomic::{AtomicBool, Ordering};

    use versi_backend::{NodeVersion, ShellType};
    use versi_core::auto_update::{AutoUpdateError, UpdateProgress};
    use versi_core::{AppUpdate, UpdateDownload};
    use versi_shell::VerificationResult;

    use super::super::test_app;
    use super::*;
    use crate::backend_kind::BackendKind;
    use crate::message::InitResult;
    use crate::saver::BackgroundSaver;
    use crate::settings::{AppUpdateBehavior, ThemeSetting};
    use crate::state::{Operation, Page, RemoteData, RemoteKind};
    use crate::test_fixtures::{installed, schedule_with_eol_major};

    thread_local! {
        static LAUNCHES: Cell<u32> = const { Cell::new(0) };
    }

    /// An app ready to restart, whose launches [`launches`] counts.
    fn counted_app() -> Versi {
        let mut app = ready_app();
        LAUNCHES.set(0);
        app.restart_app = || {
            LAUNCHES.set(LAUNCHES.get() + 1);
            Ok(())
        };
        app
    }

    fn launches() -> u32 {
        LAUNCHES.get()
    }

    fn node(major: u32) -> NodeVersion {
        NodeVersion::new(major, 0, 0)
    }

    fn install(major: u32) -> Operation {
        Operation::Install {
            version: node(major),
        }
    }

    fn uninstall(major: u32) -> Operation {
        Operation::Uninstall {
            version: node(major),
        }
    }

    fn ended(operation: Operation, result: Result<(), AppError>) -> Message {
        Message::OperationComplete { operation, result }
    }

    fn operation_failure() -> AppError {
        AppError::operation_failed("Install", "no network".to_string())
    }

    fn flag_toggled(enabled: bool) -> Message {
        Message::ShellFlagToggled("corepack_enabled", enabled)
    }

    /// The end of a detection that found `kinds` and uses the first of them.
    fn initialized(kinds: &[BackendKind]) -> Message {
        let backend = kinds.first().map(|kind| {
            let backend = versi_backend::DetectedBackend {
                version: None,
                manager: kind.provider().default_manager(),
            };
            (*kind, backend)
        });
        Message::Initialized(Box::new(InitResult {
            backend,
            detected_backends: kinds.to_vec(),
        }))
    }

    /// Closes the reports of failures, of which there have to be `count`.
    fn dismiss_failures(app: &mut Versi, count: usize) {
        let ids: Vec<usize> = app
            .main_state()
            .notices
            .iter()
            .map(|notice| notice.id)
            .collect();
        assert_eq!(ids.len(), count);
        for id in ids {
            assert_eq!(launches(), 0, "a failure is still being reported");
            let _ = app.update(Message::DismissNotice(id));
        }
    }

    fn release(version: &str) -> AppUpdate {
        AppUpdate {
            latest_version: version.to_string(),
            release_url: "https://example.com/release".to_string(),
            download: Some(UpdateDownload {
                url: "https://example.com/download.zip".to_string(),
                size: 42,
                sha256: String::new(),
            }),
        }
    }

    fn failure() -> AppError {
        AppError::auto_update_failed("apply", "disk full".to_string())
    }

    /// Runs check number `request_seq`, with `found` as its result.
    fn check(app: &mut Versi, request_seq: u64, found: Option<AppUpdate>) {
        let _ = app.check_for_app_update();
        let _ = app.update(Message::AppUpdateChecked {
            request_seq,
            result: Box::new(Ok(found)),
        });
    }

    /// An app whose first check found 0.10.0, which is now being extracted.
    fn extracting_app() -> Versi {
        let mut app = test_app();
        check(&mut app, 1, Some(release("0.10.0")));
        let _ = app.update(Message::StartAppUpdate);
        let _ = app.update(Message::AppUpdateProgress(UpdateProgress::Extracting));
        app
    }

    fn ready_app() -> Versi {
        let mut app = extracting_app();
        let _ = app.update(Message::AppUpdateComplete(Box::new(Ok(()))));
        app
    }

    fn failed_app() -> Versi {
        let mut app = extracting_app();
        let _ = app.update(Message::AppUpdateComplete(Box::new(Err(failure()))));
        app
    }

    fn is_extracting(app: &Versi, version: &str) -> bool {
        matches!(
            &app.app_update,
            AppUpdateState::InProgress { update, progress: UpdateProgress::Extracting }
                if update.latest_version == version
        )
    }

    fn is_ready(app: &Versi, version: &str) -> bool {
        matches!(
            &app.app_update,
            AppUpdateState::ReadyToRestart(update) if update.latest_version == version
        )
    }

    #[test]
    fn update_starts_only_when_available_or_failed_with_a_download() {
        let downloadable = || release("0.10.0");
        let in_progress = |progress| AppUpdateState::InProgress {
            update: downloadable(),
            progress,
        };
        let started = UpdateProgress::Downloading {
            downloaded: 0,
            total: 42,
        };

        for (initial, starts) in [
            (AppUpdateState::Available(downloadable()), true),
            (
                AppUpdateState::Failed {
                    update: downloadable(),
                    error: failure(),
                },
                true,
            ),
            (
                AppUpdateState::Available(AppUpdate {
                    download: None,
                    ..downloadable()
                }),
                false,
            ),
            (AppUpdateState::NoUpdate, false),
            (in_progress(UpdateProgress::Extracting), false),
            (in_progress(UpdateProgress::Applying), false),
            (AppUpdateState::ReadyToRestart(downloadable()), false),
            (AppUpdateState::Restarting(downloadable()), false),
        ] {
            let mut app = test_app();
            let case = format!("{initial:?}");
            app.app_update = initial;

            let _ = app.handle_start_app_update();

            let is_started = matches!(
                app.app_update,
                AppUpdateState::InProgress { progress, .. } if progress == started
            );
            assert_eq!(is_started, starts, "{case}");
        }
    }

    #[test]
    fn turning_checks_off_keeps_an_update_that_has_started() {
        let mut app = extracting_app();
        let _ = app.update(Message::AppUpdateBehaviorChanged(
            AppUpdateBehavior::DoNotCheck,
        ));
        assert!(is_extracting(&app, "0.10.0"), "{:?}", app.app_update);

        let mut app = ready_app();
        let _ = app.update(Message::AppUpdateBehaviorChanged(
            AppUpdateBehavior::DoNotCheck,
        ));
        assert!(is_ready(&app, "0.10.0"), "{:?}", app.app_update);
    }

    #[test]
    fn a_check_does_not_replace_an_update_that_has_started() {
        for found in [Some("0.11.0"), None] {
            let mut app = extracting_app();
            check(&mut app, 2, found.map(release));
            assert!(is_extracting(&app, "0.10.0"), "{:?}", app.app_update);

            let mut app = ready_app();
            check(&mut app, 2, found.map(release));
            assert!(is_ready(&app, "0.10.0"), "{:?}", app.app_update);
        }
    }

    #[test]
    fn switching_the_backend_neither_repeats_nor_forgets_an_update_that_has_started() {
        let switch_backend = |app: &mut Versi| {
            app.settings.app_update_behavior = AppUpdateBehavior::AutomaticallyUpdate;
            app.main_state_mut().detected_backends = vec![BackendKind::Fnm, BackendKind::Nvm];
            let _ = app.update(Message::PreferredBackendChanged(BackendKind::Nvm));
            assert!(matches!(app.state, AppState::Loading));
        };
        let finish_switch = |app: &mut Versi| {
            let _ = app.update(initialized(&[BackendKind::Nvm, BackendKind::Fnm]));
            check(app, 2, Some(release("0.10.0")));
        };

        let mut app = extracting_app();
        switch_backend(&mut app);
        finish_switch(&mut app);
        assert!(is_extracting(&app, "0.10.0"), "{:?}", app.app_update);

        let mut app = extracting_app();
        switch_backend(&mut app);
        let _ = app.update(Message::AppUpdateComplete(Box::new(Ok(()))));
        finish_switch(&mut app);
        assert!(is_ready(&app, "0.10.0"), "{:?}", app.app_update);
    }

    #[test]
    fn a_check_answered_during_a_backend_switch_is_taken_and_frees_the_next() {
        let mut app = test_app();
        let _ = app.check_for_app_update();
        app.main_state_mut().detected_backends = vec![BackendKind::Fnm, BackendKind::Nvm];
        let _ = app.update(Message::PreferredBackendChanged(BackendKind::Nvm));
        let _ = app.update(Message::AppUpdateChecked {
            request_seq: 1,
            result: Box::new(Ok(Some(release("0.10.0")))),
        });
        assert!(matches!(app.app_update, AppUpdateState::Available(_)));
        assert!(!app.app_update_check.is_loading());
    }

    #[test]
    fn automatic_updates_start_when_found_and_again_after_a_failure() {
        let mut app = test_app();
        app.settings.app_update_behavior = AppUpdateBehavior::AutomaticallyUpdate;

        check(&mut app, 1, Some(release("0.10.0")));
        assert!(matches!(app.app_update, AppUpdateState::InProgress { .. }));

        let _ = app.update(Message::AppUpdateComplete(Box::new(Err(failure()))));
        check(&mut app, 2, Some(release("0.10.0")));
        assert!(matches!(app.app_update, AppUpdateState::InProgress { .. }));
    }

    #[test]
    fn a_failed_restart_is_reported_and_leaves_the_update_ready() {
        let mut app = ready_app();
        app.restart_app = || Err(AutoUpdateError::Invalid("app bundle not found".to_string()));

        let _ = app.update(Message::RestartApp);

        assert!(is_ready(&app, "0.10.0"), "{:?}", app.app_update);
        let notices = &app.main_state().notices;
        assert_eq!(notices.len(), 1);
        assert!(notices[0].message.contains("app bundle not found"));
    }

    #[test]
    fn a_second_click_on_restart_does_not_launch_the_app_again() {
        let mut app = counted_app();

        let _ = app.update(Message::RestartApp);
        let _ = app.update(Message::RestartApp);
        assert_eq!(launches(), 1);

        check(&mut app, 2, Some(release("0.11.0")));
        assert!(
            matches!(
                &app.app_update,
                AppUpdateState::Restarting(update) if update.latest_version == "0.10.0"
            ),
            "{:?}",
            app.app_update
        );
    }

    #[test]
    fn a_restart_waits_for_all_work_whatever_order_it_ends_in() {
        // Two installs run, an uninstall waits for them, and one shell write waits for another.
        const ENDINGS: u32 = 5;
        // At most two installs and a shell write run at a time.
        const CHOICES: usize = 3;

        let mut app = counted_app();
        for order in 0..CHOICES.pow(ENDINGS) {
            app.app_update = AppUpdateState::ReadyToRestart(release("0.10.0"));
            LAUNCHES.set(0);
            let _ = app.update(Message::StartInstall(node(22)));
            let _ = app.update(Message::StartInstall(node(20)));
            let _ = app.update(Message::RequestUninstall(node(18)));
            let _ = app.update(flag_toggled(true));
            let _ = app.update(flag_toggled(false));
            let _ = app.update(Message::RestartApp);

            for ending in 0..ENDINGS {
                assert_eq!(launches(), 0, "order {order}, ending {ending}");
                let mut endings: Vec<Message> = app
                    .main_state()
                    .operation_queue
                    .running()
                    .map(|operation| ended(operation, Ok(())))
                    .collect();
                if app.shell_writer.current().is_some() {
                    endings.push(Message::ShellConfigWritten(Ok(())));
                }
                let choice = order / CHOICES.pow(ending) % endings.len();
                let _ = app.update(endings.swap_remove(choice));
            }

            let _ = app.update(Message::Tick);
            assert_eq!(launches(), 1, "order {order}");
        }
    }

    #[test]
    fn a_restart_also_waits_for_what_is_added_while_it_waits() {
        let mut app = counted_app();
        let versions = ["v18.0.0", "v18.1.0"].map(|version| installed(version, false));
        app.main_state_mut().env.update_versions(versions.to_vec());
        let _ = app.update(Message::StartInstall(node(22)));
        let _ = app.update(Message::RestartApp);

        let _ = app.update(Message::RequestRemoveMajor(18));
        let _ = app.update(Message::ConfirmRemove);
        let _ = app.update(ended(install(22), Ok(())));
        let steps = app.main_state().operation_queue.len();
        assert_eq!(steps, 2);
        for _ in 0..steps {
            assert_eq!(launches(), 0);
            let step = app
                .main_state()
                .operation_queue
                .running()
                .next()
                .expect("a step runs");
            let _ = app.update(flag_toggled(true));
            let _ = app.update(ended(step, Ok(())));
            assert_eq!(launches(), 0);
            let _ = app.update(Message::ShellConfigWritten(Ok(())));
        }
        assert_eq!(launches(), 1);
    }

    #[test]
    fn a_restart_called_off_does_not_happen_until_it_is_asked_for_again() {
        let mut app = counted_app();
        let _ = app.update(Message::StartInstall(node(22)));
        let _ = app.update(flag_toggled(true));
        let _ = app.update(Message::RestartApp);
        let _ = app.update(Message::CancelRestart);

        let _ = app.update(ended(install(22), Ok(())));
        let _ = app.update(Message::ShellConfigWritten(Ok(())));
        let _ = app.update(Message::Tick);
        assert_eq!(launches(), 0);
        assert!(is_ready(&app, "0.10.0"), "{:?}", app.app_update);

        let _ = app.update(Message::RestartApp);
        assert_eq!(launches(), 1);
    }

    #[test]
    fn a_restart_waits_until_the_failure_of_the_last_work_was_reported() {
        let mut app = counted_app();
        let _ = app.update(Message::StartInstall(node(22)));
        let _ = app.update(Message::RestartApp);
        let _ = app.update(ended(install(22), Err(operation_failure())));

        // Another click on the way does not take the report away.
        let _ = app.update(Message::RestartApp);
        dismiss_failures(&mut app, 1);
        assert_eq!(launches(), 1);
    }

    #[test]
    fn a_shell_that_cannot_be_set_up_is_reported_before_the_restart() {
        let mut app = counted_app();
        let _ = app.check_shell_setup();
        let _ = app.update(Message::ShellSetupChecked {
            backend: BackendKind::Fnm,
            request_seq: 1,
            results: vec![(ShellType::Bash, VerificationResult::NotConfigured)],
        });
        let _ = app.update(Message::ConfigureShell(ShellType::Bash));
        let _ = app.update(Message::RestartApp);
        let error = AppError::ShellNotSupported { shell: "Bash" };
        let _ = app.update(Message::ShellConfigWritten(Err(error)));

        dismiss_failures(&mut app, 1);
        assert_eq!(launches(), 1);
    }

    #[test]
    fn a_failure_reported_before_the_click_does_not_hold_the_restart_up() {
        let mut app = counted_app();
        let _ = app.update(Message::StartInstall(node(22)));
        let _ = app.update(ended(install(22), Err(operation_failure())));
        assert_eq!(app.main_state().notices.len(), 1);

        let _ = app.update(Message::RestartApp);
        assert_eq!(launches(), 1);
    }

    #[test]
    fn a_restart_waits_for_the_answer_to_an_open_dialog_and_the_work_it_adds() {
        let mut app = counted_app();
        app.main_state_mut()
            .env
            .update_versions(vec![installed("v18.0.0", true)]);
        let _ = app.update(Message::StartInstall(node(22)));
        let _ = app.update(Message::RestartApp);
        let _ = app.update(Message::RequestUninstall(node(18)));
        let _ = app.update(ended(install(22), Ok(())));
        let _ = app.update(Message::Navigate(Page::Settings));
        assert_eq!(launches(), 0);

        let _ = app.update(Message::ConfirmRemove);
        assert_eq!(launches(), 0);
        let _ = app.update(ended(uninstall(18), Ok(())));
        assert_eq!(launches(), 1);
    }

    #[test]
    fn closing_the_dialog_a_restart_still_waits_for_calls_the_restart_off() {
        for result in [Ok(()), Err(operation_failure())] {
            for close in [
                Message::Dismiss,
                // There is nothing to update.
                Message::ConfirmUpdateAll,
                Message::PreferredBackendChanged(BackendKind::Nvm),
            ] {
                let case = format!("{result:?}, {close:?}");
                let mut app = counted_app();
                app.main_state_mut().detected_backends = vec![BackendKind::Fnm, BackendKind::Nvm];
                let _ = app.update(Message::StartInstall(node(22)));
                let _ = app.update(Message::RestartApp);
                let _ = app.update(Message::OpenUpdateAll);
                let _ = app.update(ended(install(22), result.clone()));

                let _ = app.update(close);
                if matches!(app.state, AppState::Loading) {
                    let _ = app.update(initialized(&[BackendKind::Nvm, BackendKind::Fnm]));
                }
                let _ = app.update(Message::Tick);
                assert!(app.main_state().overlay.is_none(), "{case}");
                assert_eq!(launches(), 0, "{case}");
                assert!(is_ready(&app, "0.10.0"), "{case}: {:?}", app.app_update);

                let _ = app.update(Message::RestartApp);
                assert_eq!(launches(), 1, "{case}");
            }
        }
    }

    #[test]
    fn a_restart_goes_on_waiting_for_work_when_a_dialog_is_closed() {
        for work in [Message::StartInstall(node(22)), flag_toggled(true)] {
            let end = match &work {
                Message::StartInstall(_) => ended(install(22), Ok(())),
                _ => Message::ShellConfigWritten(Ok(())),
            };
            let mut app = counted_app();
            let _ = app.update(work);
            let _ = app.update(Message::RestartApp);
            let _ = app.update(Message::OpenUpdateAll);
            let _ = app.update(Message::Dismiss);
            assert_eq!(launches(), 0);

            let _ = app.update(end);
            assert_eq!(launches(), 1);
        }
    }

    #[test]
    fn work_still_starts_while_a_restart_waits() {
        let mut app = counted_app();
        let _ = app.update(Message::StartInstall(node(22)));
        let _ = app.update(Message::RestartApp);
        assert_eq!(app.update(Message::StartInstall(node(20))).units(), 1);
        assert_eq!(app.update(flag_toggled(true)).units(), 1);

        let _ = app.update(Message::RequestUninstall(node(18)));
        let reload = app.update(ended(install(22), Ok(()))).units();
        let reload_and_uninstall = app.update(ended(install(20), Ok(()))).units();
        assert_eq!(reload_and_uninstall, reload + 1);
    }

    #[test]
    fn a_backend_switch_neither_forgets_a_waiting_restart_nor_the_work_it_waits_for() {
        let mut app = counted_app();
        app.main_state_mut().detected_backends = vec![BackendKind::Fnm, BackendKind::Nvm];
        let _ = app.update(Message::StartInstall(node(22)));
        let _ = app.update(flag_toggled(true));
        let _ = app.update(flag_toggled(false));
        let _ = app.update(Message::RestartApp);

        // Refused while the install runs, whose end nobody would wait for otherwise.
        let _ = app.update(Message::PreferredBackendChanged(BackendKind::Nvm));
        let _ = app.update(ended(install(22), Ok(())));
        let _ = app.update(Message::PreferredBackendChanged(BackendKind::Nvm));
        assert!(matches!(app.state, AppState::Loading));
        let _ = app.update(Message::ShellConfigWritten(Ok(())));
        let _ = app.update(initialized(&[BackendKind::Nvm, BackendKind::Fnm]));
        assert_eq!(launches(), 0);
        let _ = app.update(Message::ShellConfigWritten(Ok(())));
        assert_eq!(launches(), 1);
    }

    #[test]
    fn work_that_ends_during_a_backend_switch_is_followed_by_the_restart_after_it() {
        let mut app = counted_app();
        app.main_state_mut().detected_backends = vec![BackendKind::Fnm, BackendKind::Nvm];
        let _ = app.update(flag_toggled(true));
        let _ = app.update(Message::RestartApp);
        let _ = app.update(Message::PreferredBackendChanged(BackendKind::Nvm));
        let _ = app.update(Message::ShellConfigWritten(Ok(())));
        assert_eq!(launches(), 0);

        let _ = app.update(initialized(&[BackendKind::Nvm, BackendKind::Fnm]));
        assert_eq!(launches(), 1);
    }

    #[test]
    fn a_waiting_restart_does_not_interrupt_onboarding() {
        let mut app = counted_app();
        app.main_state_mut().detected_backends = vec![BackendKind::Fnm, BackendKind::Nvm];
        let _ = app.update(flag_toggled(true));
        let _ = app.update(Message::RestartApp);
        let _ = app.update(Message::PreferredBackendChanged(BackendKind::Nvm));
        // Both backends were removed meanwhile.
        let _ = app.update(initialized(&[]));
        assert!(matches!(app.state, AppState::Onboarding(_)));

        for message in [
            Message::ShellConfigWritten(Ok(())),
            Message::OnboardingNext,
            Message::OnboardingNext,
            Message::OnboardingInstallBackend,
            Message::OnboardingConfirmInstallBackend,
            Message::Tick,
            Message::OnboardingBackendInstallResult(Ok(())),
            Message::ShellSetupChecked {
                backend: BackendKind::Nvm,
                request_seq: 1,
                results: vec![(
                    ShellType::Bash,
                    VerificationResult::FunctionalButNotInConfig,
                )],
            },
            Message::OnboardingNext,
        ] {
            let _ = app.update(message);
            assert_eq!(launches(), 0);
        }
        assert!(matches!(app.state, AppState::Loading));

        let _ = app.update(initialized(&[BackendKind::Nvm]));
        assert_eq!(launches(), 1);
    }

    #[test]
    fn neither_a_newer_release_nor_turning_checks_off_ends_the_wait_for_a_restart() {
        let mut app = counted_app();
        app.settings.app_update_behavior = AppUpdateBehavior::AutomaticallyUpdate;
        let _ = app.update(Message::StartInstall(node(22)));
        let _ = app.update(Message::RestartApp);

        check(&mut app, 2, Some(release("0.11.0")));
        check(&mut app, 3, None);
        let _ = app.update(Message::AppUpdateBehaviorChanged(
            AppUpdateBehavior::DoNotCheck,
        ));
        let _ = app.update(Message::StartAppUpdate);
        assert!(
            matches!(
                &app.app_update,
                AppUpdateState::RestartWhenIdle(update) if update.latest_version == "0.10.0"
            ),
            "{:?}",
            app.app_update
        );

        let _ = app.update(ended(install(22), Ok(())));
        assert_eq!(launches(), 1);
    }

    #[test]
    fn a_waiting_restart_that_cannot_be_launched_is_reported_and_not_tried_again_by_itself() {
        let mut app = counted_app();
        let launch = app.restart_app;
        app.restart_app = || Err(AutoUpdateError::Invalid("app bundle not found".to_string()));
        let _ = app.update(Message::StartInstall(node(22)));
        let _ = app.update(Message::RestartApp);
        let reload = app.update(ended(install(22), Ok(())));
        assert_ne!(reload.units(), 0, "the list should be reloaded");
        assert!(is_ready(&app, "0.10.0"), "{:?}", app.app_update);

        app.restart_app = launch;
        dismiss_failures(&mut app, 1);
        assert_eq!(launches(), 0);

        let _ = app.update(Message::RestartApp);
        assert_eq!(launches(), 1);
    }

    #[test]
    fn nothing_starts_once_the_new_version_was_launched() {
        let mut app = counted_app();
        let _ = app.update(Message::RestartApp);

        for message in [Message::StartInstall(node(22)), flag_toggled(true)] {
            assert_eq!(app.update(message).units(), 0);
        }
    }

    #[test]
    fn settings_and_cache_are_saved_before_the_new_version_is_launched() {
        static SETTINGS: AtomicBool = AtomicBool::new(false);
        static CACHE: AtomicBool = AtomicBool::new(false);
        static BOTH_AT_LAUNCH: AtomicBool = AtomicBool::new(false);

        let mut app = ready_app();
        app.settings_saver = BackgroundSaver::new(|_| SETTINGS.store(true, Ordering::SeqCst));
        app.cache_saver = BackgroundSaver::new(|_| CACHE.store(true, Ordering::SeqCst));
        app.restart_app = || {
            let both = SETTINGS.load(Ordering::SeqCst) && CACHE.load(Ordering::SeqCst);
            BOTH_AT_LAUNCH.store(both, Ordering::SeqCst);
            Ok(())
        };
        let _ = app.update(Message::ThemeChanged(ThemeSetting::Dark));
        let _ = app.fetch_remote(RemoteKind::Schedule);
        let _ = app.update(Message::RemoteFetched {
            kind: RemoteKind::Schedule,
            request_seq: 1,
            result: Box::new(Ok(RemoteData::Schedule(schedule_with_eol_major(16)))),
        });

        let _ = app.update(Message::RestartApp);
        assert!(BOTH_AT_LAUNCH.load(Ordering::SeqCst));
    }

    #[test]
    fn a_failure_lasts_until_another_release_is_found() {
        let mut app = failed_app();

        check(&mut app, 2, Some(release("0.10.0")));
        assert!(
            matches!(&app.app_update, AppUpdateState::Failed { error, .. } if *error == failure()),
            "{:?}",
            app.app_update
        );

        check(&mut app, 3, Some(release("0.11.0")));
        assert!(
            matches!(
                &app.app_update,
                AppUpdateState::Available(update) if update.latest_version == "0.11.0"
            ),
            "{:?}",
            app.app_update
        );
    }

    #[test]
    fn a_retry_downloads_what_the_last_check_found() {
        let mut replaced = release("0.10.0");
        if let Some(download) = &mut replaced.download {
            download.sha256 = "replaced".to_string();
        }
        let mut app = failed_app();
        check(&mut app, 2, Some(replaced));
        let download = app.app_update.start().expect("the update can be retried");
        assert_eq!(download.sha256, "replaced");

        let mut app = failed_app();
        let without_download = AppUpdate {
            download: None,
            ..release("0.10.0")
        };
        check(&mut app, 2, Some(without_download));
        assert!(
            matches!(app.app_update, AppUpdateState::Available(_)),
            "{:?}",
            app.app_update
        );
    }
}
