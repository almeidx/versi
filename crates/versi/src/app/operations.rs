//! Install, uninstall and set-default operations, and the quick actions built from them.
//!
//! Every operation goes through the queue: installs run concurrently, or one at a time with a
//! single-version backend; uninstall and set-default run one at a time once no install is active.
//! A quick action queues several operations as a batch; the first failure cancels whatever the
//! batch has not started, except for operations the user also asked for on their own.

use std::sync::Arc;
use std::time::Duration;

use iced::Task;
use iced::futures::SinkExt;
use versi_backend::{BackendError, NodeVersion, VersionManager};

use crate::error::AppError;
use crate::format::count;
use crate::message::Message;
use crate::plan;
use crate::state::{AppState, Modal, Operation, Overlay};

use super::Versi;
use super::async_helpers::run_with_timeout;

const INSTALL_TIMEOUT: Duration = Duration::from_mins(10);
const EXCLUSIVE_TIMEOUT: Duration = Duration::from_mins(1);

impl Versi {
    pub(super) fn handle_start_install(&mut self, version: NodeVersion) -> Task<Message> {
        self.run_step(Operation::Install { version })
    }

    pub(super) fn handle_set_default(&mut self, version: NodeVersion) -> Task<Message> {
        let AppState::Main(state) = &self.state else {
            return Task::none();
        };
        if state.env.default_version == Some(version) {
            return Task::none();
        }
        self.run_step(Operation::SetDefault { version })
    }

    /// Uninstalls right away, except for the default version, which asks first.
    pub(super) fn handle_request_uninstall(&mut self, version: NodeVersion) -> Task<Message> {
        let AppState::Main(state) = &mut self.state else {
            return Task::none();
        };
        if state.env.default_version == Some(version) {
            state.overlay = Some(Overlay::Dialog(Modal::ConfirmRemove {
                title: format!("Uninstall {version}?"),
                versions: vec![version],
            }));
            return Task::none();
        }
        self.run_step(Operation::Uninstall { version })
    }

    pub(super) fn handle_request_remove_older(&mut self, major: u32) {
        if let AppState::Main(state) = &mut self.state {
            let versions = plan::older_in_major(&state.env.installed_versions, major);
            if !versions.is_empty() {
                state.overlay = Some(Overlay::Dialog(Modal::ConfirmRemove {
                    title: format!("Remove older Node {major} versions?"),
                    versions,
                }));
            }
        }
    }

    pub(super) fn handle_request_remove_major(&mut self, major: u32) {
        if let AppState::Main(state) = &mut self.state {
            let versions: Vec<NodeVersion> = state
                .env
                .installed_versions
                .iter()
                .map(|installed| installed.version)
                .filter(|version| version.major == major)
                .collect();
            if !versions.is_empty() {
                state.overlay = Some(Overlay::Dialog(Modal::ConfirmRemove {
                    title: format!("Remove all Node {major} versions?"),
                    versions,
                }));
            }
        }
    }

    pub(super) fn handle_confirm_remove(&mut self) -> Task<Message> {
        let AppState::Main(state) = &mut self.state else {
            return Task::none();
        };
        let Some(Overlay::Dialog(Modal::ConfirmRemove { versions, .. })) = state.overlay.take()
        else {
            return Task::none();
        };
        let steps = versions
            .into_iter()
            .map(|version| Operation::Uninstall { version })
            .collect();
        self.run_batch("Removing", steps)
    }

    pub(super) fn handle_confirm_update_all(&mut self) -> Task<Message> {
        let AppState::Main(state) = &mut self.state else {
            return Task::none();
        };
        let Some(Overlay::Dialog(Modal::UpdateAll { remove_old })) = state.overlay.take() else {
            return Task::none();
        };
        let steps = plan::update_steps(&state.env.installed_versions, &state.updates, remove_old);
        self.run_batch("Updating", steps)
    }

    /// Installs the newest release of one major; the default follows like in "Update All".
    pub(super) fn handle_update_major(&mut self, major: u32) -> Task<Message> {
        let AppState::Main(state) = &self.state else {
            return Task::none();
        };
        let updates: Vec<_> = state.update_for(major).into_iter().collect();
        let steps = plan::update_steps(&state.env.installed_versions, &updates, false);
        self.run_batch("Updating", steps)
    }

    pub(super) fn handle_confirm_clean_up(&mut self) -> Task<Message> {
        let AppState::Main(state) = &mut self.state else {
            return Task::none();
        };
        let Some(Overlay::Dialog(Modal::CleanUp { older, end_of_life })) = state.overlay.take()
        else {
            return Task::none();
        };
        let steps = plan::cleanup(
            &state.env.installed_versions,
            state.available_versions.schedule.as_ref(),
            state.today,
            older,
            end_of_life,
        )
        .into_iter()
        .map(|version| Operation::Uninstall { version })
        .collect();
        self.run_batch("Cleaning up", steps)
    }

    /// Stops the batch after the operations that are already running.
    pub(super) fn handle_cancel_batch(&mut self) {
        if let AppState::Main(state) = &mut self.state {
            state.operation_queue.cancel_batch();
        }
    }

    fn run_step(&mut self, step: Operation) -> Task<Message> {
        if let AppState::Main(state) = &mut self.state {
            state.operation_queue.enqueue(step);
        }
        self.start_next_operations()
    }

    /// Queues `steps` as a batch that the status bar shows under `label`. They join the batch
    /// in progress if there is one; a single step runs on its own.
    fn run_batch(&mut self, label: &'static str, steps: Vec<Operation>) -> Task<Message> {
        if let AppState::Main(state) = &mut self.state {
            state.operation_queue.enqueue_batch(label, steps);
        }
        self.start_next_operations()
    }

    fn start_next_operations(&mut self) -> Task<Message> {
        let AppState::Main(state) = &mut self.state else {
            return Task::none();
        };
        Task::batch(
            state
                .operation_queue
                .start_next()
                .into_iter()
                .map(|operation| run_operation(state.backend.clone(), operation)),
        )
    }

    pub(super) fn handle_install_progress(
        &mut self,
        version: NodeVersion,
        progress: versi_backend::InstallProgress,
    ) {
        if let AppState::Main(state) = &mut self.state {
            state
                .operation_queue
                .set_install_progress(version, progress);
        }
    }

    /// Records the outcome of `operation`, then starts whatever is next and reloads the list.
    pub(super) fn handle_operation_complete(
        &mut self,
        operation: Operation,
        result: Result<(), AppError>,
    ) -> Task<Message> {
        if let AppState::Main(state) = &mut self.state {
            // Only a running operation can be the batch's step. A report left over from before a
            // backend switch counts only if this queue is running the same operation again.
            if let Err(error) = result {
                let skipped = state.operation_queue.fail(&operation);
                let action = match operation {
                    Operation::Install { version } => format!("install {version}"),
                    Operation::Uninstall { version } => format!("uninstall {version}"),
                    Operation::SetDefault { version } => format!("set {version} as default"),
                };
                let reason = match error {
                    AppError::OperationFailed { details, .. } => details.to_string(),
                    other => other.to_string(),
                };
                let skipped = if skipped > 0 {
                    format!(
                        " Skipped {} that had not started.",
                        count(skipped, "step", "steps")
                    )
                } else {
                    String::new()
                };
                state.report_error(format!("Failed to {action}: {reason}.{skipped}"));
            } else {
                state.operation_queue.complete(&operation);
            }
        }

        Task::batch([
            self.start_next_operations(),
            self.handle_refresh_environment(),
        ])
    }
}

/// Run `operation` on the backend and report its outcome, and for an install its progress.
fn run_operation(backend: Arc<dyn VersionManager>, operation: Operation) -> Task<Message> {
    let version = operation.version();
    let text = version.to_string();
    match operation {
        Operation::Install { .. } => run_install(backend, version),
        Operation::Uninstall { .. } => run_exclusive("Uninstall", operation, async move {
            backend.uninstall(&text).await
        }),
        Operation::SetDefault { .. } => run_exclusive("Set default", operation, async move {
            backend.set_default(&text).await
        }),
    }
}

fn run_exclusive(
    name: &'static str,
    operation: Operation,
    action: impl Future<Output = Result<(), BackendError>> + Send + 'static,
) -> Task<Message> {
    Task::perform(
        run_with_timeout(EXCLUSIVE_TIMEOUT, name, action, move |error| {
            AppError::operation_failed(name, error)
        }),
        move |result| Message::OperationComplete { operation, result },
    )
}

fn run_install(backend: Arc<dyn VersionManager>, version: NodeVersion) -> Task<Message> {
    Task::stream(iced::stream::channel(
        32,
        move |mut sender: iced::futures::channel::mpsc::Sender<Message>| async move {
            let (progress_tx, mut progress_rx) = tokio::sync::mpsc::channel(64);

            let install = tokio::spawn(async move {
                run_with_timeout(
                    INSTALL_TIMEOUT,
                    "Installation",
                    backend.install(&version.to_string(), progress_tx),
                    |error| AppError::operation_failed("Install", error),
                )
                .await
            });

            while let Some(progress) = progress_rx.recv().await {
                let _ = sender
                    .send(Message::InstallProgress { version, progress })
                    .await;
            }

            let result = install.await.unwrap_or_else(|error| {
                Err(AppError::operation_failed(
                    "Install",
                    format!("install task panicked: {error}"),
                ))
            });
            let operation = Operation::Install { version };
            let _ = sender
                .send(Message::OperationComplete { operation, result })
                .await;
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::super::test_app;
    use super::*;
    use crate::backend_kind::BackendKind;
    use crate::state::RemoteData;
    use crate::test_fixtures::{installed, main_state_for, remote};

    fn version(text: &str) -> NodeVersion {
        text.parse().expect("test version should parse")
    }

    /// An app with `default` and `others` installed that offers v22.8.0 as an update.
    fn app_with_update(default: &str, others: &[&str]) -> Versi {
        app_with_update_on(BackendKind::Fnm, default, others)
    }

    fn app_with_update_on(kind: BackendKind, default: &str, others: &[&str]) -> Versi {
        let mut app = test_app();
        *app.main_state_mut() = main_state_for(kind);
        let state = app.main_state_mut();
        let mut versions = vec![installed(default, true)];
        versions.extend(others.iter().map(|version| installed(version, false)));
        state.env.update_versions(versions);
        state
            .available_versions
            .store(RemoteData::Versions(vec![remote("v22.8.0", None)]));
        app.refresh_derived();
        app
    }

    fn update_all_and_remove_old(app: &mut Versi) {
        let _ = app.update(Message::OpenUpdateAll);
        let _ = app.update(Message::UpdateAllRemoveOldToggled(true));
        let _ = app.update(Message::ConfirmUpdateAll);
    }

    fn running(app: &Versi) -> Vec<Operation> {
        app.main_state().operation_queue.running().collect()
    }

    fn failure() -> Result<(), AppError> {
        Err(AppError::operation_failed("Install", "boom".to_string()))
    }

    #[test]
    fn uninstalling_the_default_version_asks_first() {
        let mut app = test_app();
        app.main_state_mut()
            .env
            .update_versions(vec![installed("v22.1.0", true)]);

        let _ = app.handle_request_uninstall(version("v22.1.0"));
        assert!(matches!(
            app.main_state().overlay,
            Some(Overlay::Dialog(Modal::ConfirmRemove { .. }))
        ));
        let uninstall = Operation::Uninstall {
            version: version("v22.1.0"),
        };
        assert!(!app.main_state().operation_queue.contains(&uninstall));

        let _ = app.handle_confirm_remove();
        assert!(app.main_state().operation_queue.contains(&uninstall));
    }

    #[test]
    fn only_a_single_version_backend_runs_requested_installs_one_after_the_other() {
        let first = Operation::Install {
            version: version("v22.8.0"),
        };
        let second = Operation::Install {
            version: version("v20.19.0"),
        };
        for (kind, at_once) in [
            (BackendKind::Fnm, vec![first, second]),
            (BackendKind::Nvm, vec![first, second]),
            (BackendKind::Pnpm, vec![first]),
        ] {
            let mut app = test_app();
            *app.main_state_mut() = main_state_for(kind);

            let _ = app.update(Message::StartInstall(first.version()));
            let _ = app.update(Message::StartInstall(second.version()));
            assert_eq!(running(&app), at_once, "{kind}");

            let _ = app.update(Message::OperationComplete {
                operation: first,
                result: Ok(()),
            });
            assert_eq!(running(&app), [second], "{kind}");
        }
    }

    #[test]
    fn an_update_that_waits_for_another_pnpm_install_still_runs_its_steps_in_order() {
        let mut app = app_with_update_on(BackendKind::Pnpm, "v22.3.0", &[]);
        let (new, other) = (version("v22.8.0"), version("v20.19.0"));
        let _ = app.update(Message::StartInstall(other));
        update_all_and_remove_old(&mut app);

        for operation in [
            Operation::Install { version: other },
            Operation::Install { version: new },
            Operation::SetDefault { version: new },
            Operation::Uninstall {
                version: version("v22.3.0"),
            },
        ] {
            assert_eq!(running(&app), [operation]);
            let _ = app.update(Message::OperationComplete {
                operation,
                result: Ok(()),
            });
        }
        assert_eq!(app.main_state().operation_queue.len(), 0);
    }

    #[test]
    fn an_update_that_waited_for_another_pnpm_install_removes_nothing_when_it_fails() {
        let mut app = app_with_update_on(BackendKind::Pnpm, "v22.3.0", &[]);
        let (new, other) = (version("v22.8.0"), version("v20.19.0"));
        let _ = app.update(Message::StartInstall(other));
        update_all_and_remove_old(&mut app);

        let _ = app.update(Message::OperationComplete {
            operation: Operation::Install { version: other },
            result: failure(),
        });
        let install = Operation::Install { version: new };
        assert_eq!(running(&app), [install]);

        let _ = app.update(Message::OperationComplete {
            operation: install,
            result: failure(),
        });
        assert_eq!(app.main_state().operation_queue.len(), 0);
    }

    #[test]
    fn a_failed_step_cancels_the_rest_of_its_batch_and_reports_it() {
        let mut app = test_app();
        let new = version("v22.8.0");
        let old = version("v22.3.0");
        let steps = vec![
            Operation::Install { version: new },
            Operation::SetDefault { version: new },
            Operation::Uninstall { version: old },
        ];

        let _ = app.run_batch("Updating", steps);
        assert!(app.main_state().operation_queue.batch().is_some());

        let _ = app.handle_operation_complete(Operation::Install { version: new }, failure());

        let state = app.main_state();
        assert!(state.operation_queue.batch().is_none());
        assert_eq!(state.operation_queue.len(), 0);
        assert_eq!(state.notices.len(), 1);
        let message = &state.notices[0].message;
        assert!(message.contains("v22.8.0: boom"), "{message}");
        assert!(message.contains("2 steps"), "{message}");
    }

    #[test]
    fn a_batch_runs_to_completion_in_order() {
        let mut app = test_app();
        let new = version("v22.8.0");
        let old = version("v22.3.0");

        let _ = app.run_batch(
            "Updating",
            vec![
                Operation::Install { version: new },
                Operation::SetDefault { version: new },
                Operation::Uninstall { version: old },
            ],
        );
        let _ = app.handle_operation_complete(Operation::Install { version: new }, Ok(()));
        assert_eq!(
            app.main_state().operation_queue.active_operation_for(new),
            Some(Operation::SetDefault { version: new })
        );
        let _ = app.handle_operation_complete(Operation::SetDefault { version: new }, Ok(()));
        assert_eq!(
            app.main_state().operation_queue.active_operation_for(old),
            Some(Operation::Uninstall { version: old })
        );
        let _ = app.handle_operation_complete(Operation::Uninstall { version: old }, Ok(()));

        assert!(app.main_state().operation_queue.batch().is_none());
    }

    #[test]
    fn cancelling_a_batch_drops_only_its_pending_steps() {
        let mut app = test_app();
        let (new, old, other) = (version("v22.8.0"), version("v22.3.0"), version("v18.0.0"));

        let _ = app.run_batch(
            "Updating",
            vec![
                Operation::Install { version: new },
                Operation::Uninstall { version: old },
            ],
        );
        let _ = app.handle_request_uninstall(other);

        app.handle_cancel_batch();

        let state = app.main_state();
        assert!(state.operation_queue.batch().is_none());
        let queue = &state.operation_queue;
        assert_eq!(
            queue.active_operation_for(new),
            Some(Operation::Install { version: new })
        );
        assert!(queue.contains(&Operation::Uninstall { version: other }));
        assert!(!queue.contains(&Operation::Uninstall { version: old }));
    }

    #[test]
    fn update_all_removes_nothing_when_an_install_started_before_it_fails() {
        let mut app = app_with_update("v20.0.0", &["v22.3.0", "v22.1.0"]);
        let install = Operation::Install {
            version: version("v22.8.0"),
        };

        let _ = app.update(Message::StartInstall(install.version()));
        update_all_and_remove_old(&mut app);
        let _ = app.update(Message::OperationComplete {
            operation: install,
            result: failure(),
        });

        assert_eq!(running(&app), []);
        assert_eq!(app.main_state().operation_queue.len(), 0);
    }

    #[test]
    fn update_all_does_not_remove_the_only_old_version_when_an_install_queued_before_it_fails() {
        let mut app = app_with_update("v20.0.0", &["v22.3.0", "v18.0.0"]);
        let uninstall = Operation::Uninstall {
            version: version("v18.0.0"),
        };
        let install = Operation::Install {
            version: version("v22.8.0"),
        };

        let _ = app.update(Message::RequestUninstall(uninstall.version()));
        let _ = app.update(Message::StartInstall(install.version()));
        update_all_and_remove_old(&mut app);
        let _ = app.update(Message::OperationComplete {
            operation: uninstall,
            result: Ok(()),
        });
        assert_eq!(running(&app), [install]);
        let _ = app.update(Message::OperationComplete {
            operation: install,
            result: failure(),
        });

        assert_eq!(running(&app), []);
    }

    #[test]
    fn updating_a_major_leaves_the_default_when_an_install_started_before_it_fails() {
        let mut app = app_with_update("v22.3.0", &[]);
        let install = Operation::Install {
            version: version("v22.8.0"),
        };

        let _ = app.update(Message::StartInstall(install.version()));
        let _ = app.update(Message::UpdateMajor(22));
        let _ = app.update(Message::OperationComplete {
            operation: install,
            result: failure(),
        });

        assert_eq!(running(&app), []);
    }

    #[test]
    fn cancelling_a_batch_keeps_the_steps_the_user_also_asked_for_on_their_own() {
        let mut app = app_with_update("v20.0.0", &["v22.3.0", "v22.2.0", "v22.1.0"]);
        let install = Operation::Install {
            version: version("v18.0.0"),
        };
        let uninstall = |text| Operation::Uninstall {
            version: version(text),
        };

        let _ = app.update(Message::StartInstall(install.version()));
        let _ = app.update(Message::RequestUninstall(version("v22.1.0")));
        update_all_and_remove_old(&mut app);
        let _ = app.update(Message::RequestUninstall(version("v22.2.0")));
        let _ = app.update(Message::CancelBatch);

        let queue = &app.main_state().operation_queue;
        assert!(queue.contains(&install));
        assert!(queue.contains(&uninstall("v22.1.0")));
        assert!(queue.contains(&uninstall("v22.2.0")));
        assert_eq!(queue.len(), 3);
    }

    #[test]
    fn a_failure_from_before_a_backend_switch_leaves_the_batch_alone() {
        let mut app = test_app();
        let first = Operation::Uninstall {
            version: version("v18.0.0"),
        };
        let second = Operation::Uninstall {
            version: version("v20.0.0"),
        };
        let _ = app.run_batch("Removing", vec![first, second]);

        let _ = app.handle_operation_complete(second, failure());

        let state = app.main_state();
        let batch = state.operation_queue.batch();
        assert_eq!(batch.map(|batch| batch.done), Some(0));
        assert!(state.operation_queue.contains(&second));
        assert_eq!(state.notices.len(), 1);
    }

    #[test]
    fn an_install_keeps_its_progress_when_another_operation_on_its_version_ends() {
        let mut app = test_app();
        let version = version("v22.8.0");
        let progress = versi_backend::InstallProgress::Extracting;
        let _ = app.handle_start_install(version);
        app.handle_install_progress(version, progress);

        let _ = app.handle_operation_complete(Operation::SetDefault { version }, Ok(()));

        let queue = &app.main_state().operation_queue;
        assert_eq!(queue.install_progress(version), Some(&progress));
    }

    #[test]
    fn a_quick_action_started_during_a_batch_is_cancelled_with_it() {
        let mut app = test_app();
        let (new, other) = (version("v22.8.0"), version("v20.19.0"));
        let update = |version| {
            vec![
                Operation::Install { version },
                Operation::SetDefault { version },
            ]
        };

        let _ = app.run_batch("Updating", update(new));
        let _ = app.run_batch("Updating", update(other));
        let _ = app.handle_operation_complete(Operation::Install { version: new }, failure());

        let state = app.main_state();
        assert!(state.operation_queue.batch().is_none());
        assert_eq!(state.operation_queue.len(), 0);
    }
}
