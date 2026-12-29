//! Application self-update: download, apply, and restart.

use iced::Task;
use iced::futures::SinkExt;
use log::info;

use crate::error::AppError;
use crate::message::Message;
use crate::state::{AppState, AppUpdateState};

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

    /// Starts the installed update and quits. When it cannot be started, the update stays
    /// ready, so the restart can be tried again.
    pub(super) fn handle_restart_app(&mut self) -> Task<Message> {
        if !matches!(self.app_update, AppUpdateState::ReadyToRestart(_)) {
            return Task::none();
        }
        info!("Restarting app for update");
        if let Err(error) = (self.restart_app)() {
            if let AppState::Main(state) = &mut self.state {
                let error = AppError::auto_update_failed("restart", error);
                state.report_error(format!("{error}."));
            }
            return Task::none();
        }
        self.app_update.launched();
        iced::exit()
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use versi_core::auto_update::{AutoUpdateError, UpdateProgress};
    use versi_core::{AppUpdate, UpdateDownload};

    use super::super::test_app;
    use super::*;
    use crate::backend_kind::BackendKind;
    use crate::message::InitResult;
    use crate::settings::AppUpdateBehavior;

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
            let backend = versi_backend::DetectedBackend {
                version: None,
                manager: BackendKind::Nvm.provider().default_manager(),
            };
            let _ = app.update(Message::Initialized(Box::new(InitResult {
                backend: Some((BackendKind::Nvm, backend)),
                detected_backends: vec![BackendKind::Fnm, BackendKind::Nvm],
            })));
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
        thread_local! {
            static LAUNCHES: Cell<u32> = const { Cell::new(0) };
        }
        let mut app = ready_app();
        app.restart_app = || {
            LAUNCHES.set(LAUNCHES.get() + 1);
            Ok(())
        };

        let _ = app.update(Message::RestartApp);
        let _ = app.update(Message::RestartApp);
        assert_eq!(LAUNCHES.get(), 1);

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
