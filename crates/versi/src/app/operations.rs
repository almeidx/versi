//! Install, uninstall and set-default operations, and the quick actions built from them.
//!
//! Every operation goes through the queue: installs run concurrently, uninstall and set-default
//! run one at a time once no install is active. A quick action queues several operations and
//! tracks them as a [`Batch`]; the first failure cancels whatever the batch has not started.

use std::time::Duration;

use iced::Task;
use iced::futures::SinkExt;
use versi_backend::NodeVersion;

use crate::error::AppError;
use crate::message::Message;
use crate::plan;
use crate::state::{AppState, Batch, MainState, Modal, Operation};

use super::Versi;
use super::async_helpers::run_with_timeout;

const INSTALL_TIMEOUT: Duration = Duration::from_mins(10);
const EXCLUSIVE_TIMEOUT: Duration = Duration::from_mins(1);

impl Versi {
    pub(super) fn handle_start_install(&mut self, version: NodeVersion) -> Task<Message> {
        self.run_steps("Installing", vec![Operation::Install { version }])
    }

    pub(super) fn handle_set_default(&mut self, version: NodeVersion) -> Task<Message> {
        let AppState::Main(state) = &self.state else {
            return Task::none();
        };
        if state.env.default_version == Some(version) {
            return Task::none();
        }
        self.run_steps("Setting default", vec![Operation::SetDefault { version }])
    }

    /// Uninstalls right away, except for the default version, which asks first.
    pub(super) fn handle_request_uninstall(&mut self, version: NodeVersion) -> Task<Message> {
        let AppState::Main(state) = &mut self.state else {
            return Task::none();
        };
        if state.env.default_version == Some(version) {
            state.modal = Some(Modal::ConfirmRemove {
                title: format!("Uninstall {version}?"),
                note: Some("This is your default version. Uninstalling it leaves no default set."),
                versions: vec![version],
            });
            return Task::none();
        }
        self.run_steps("Removing", vec![Operation::Uninstall { version }])
    }

    pub(super) fn handle_request_remove_older(&mut self, major: u32) {
        if let AppState::Main(state) = &mut self.state {
            let versions = plan::older_in_major(&state.env.installed_versions, major);
            if !versions.is_empty() {
                state.modal = Some(Modal::ConfirmRemove {
                    title: format!("Remove older Node {major} versions?"),
                    note: None,
                    versions,
                });
            }
        }
    }

    pub(super) fn handle_request_remove_major(&mut self, major: u32) {
        if let AppState::Main(state) = &mut self.state {
            let mut versions: Vec<NodeVersion> = state
                .env
                .installed_versions
                .iter()
                .map(|installed| installed.version)
                .filter(|version| version.major == major)
                .collect();
            versions.sort_by_key(|version| std::cmp::Reverse(*version));
            let note = versions
                .iter()
                .any(|version| state.env.default_version == Some(*version))
                .then_some(
                    "This includes your default version; no default will be set afterwards.",
                );
            if !versions.is_empty() {
                state.modal = Some(Modal::ConfirmRemove {
                    title: format!("Remove all Node {major} versions?"),
                    note,
                    versions,
                });
            }
        }
    }

    pub(super) fn handle_confirm_remove(&mut self) -> Task<Message> {
        let AppState::Main(state) = &mut self.state else {
            return Task::none();
        };
        let Some(Modal::ConfirmRemove { versions, .. }) = state.modal.take() else {
            return Task::none();
        };
        let steps = versions
            .into_iter()
            .map(|version| Operation::Uninstall { version })
            .collect();
        self.run_steps("Removing", steps)
    }

    pub(super) fn handle_confirm_update_all(&mut self) -> Task<Message> {
        let AppState::Main(state) = &mut self.state else {
            return Task::none();
        };
        let Some(Modal::UpdateAll { remove_old }) = state.modal.take() else {
            return Task::none();
        };
        let installed = &state.env.installed_versions;
        let updates = plan::updates(installed, &state.available_versions.latest_by_major);
        let steps = plan::update_steps(installed, &updates, remove_old);
        self.run_steps("Updating", steps)
    }

    /// Installs the newest release of one major; the default follows like in "Update All".
    pub(super) fn handle_update_major(&mut self, major: u32) -> Task<Message> {
        let AppState::Main(state) = &self.state else {
            return Task::none();
        };
        let installed = &state.env.installed_versions;
        let updates: Vec<plan::Update> =
            plan::updates(installed, &state.available_versions.latest_by_major)
                .into_iter()
                .filter(|update| update.to.major == major)
                .collect();
        let steps = plan::update_steps(installed, &updates, false);
        self.run_steps("Updating", steps)
    }

    pub(super) fn handle_confirm_clean_up(&mut self) -> Task<Message> {
        let AppState::Main(state) = &mut self.state else {
            return Task::none();
        };
        let Some(Modal::CleanUp { older, end_of_life }) = state.modal.take() else {
            return Task::none();
        };
        let steps = plan::cleanup(
            &state.env.installed_versions,
            state.available_versions.schedule.as_ref(),
            older,
            end_of_life,
        )
        .into_iter()
        .map(|version| Operation::Uninstall { version })
        .collect();
        self.run_steps("Cleaning up", steps)
    }

    /// Stops the batch after the operations that are already running.
    pub(super) fn handle_cancel_batch(&mut self) {
        if let AppState::Main(state) = &mut self.state
            && let Some(batch) = state.batch.take()
        {
            state
                .operation_queue
                .remove_pending_matching(|pending| batch.remaining.contains(pending));
        }
    }

    /// Queues `steps`, skipping ones already queued or running. Several steps become a batch
    /// unless one is already in progress.
    fn run_steps(&mut self, label: &'static str, steps: Vec<Operation>) -> Task<Message> {
        let AppState::Main(state) = &mut self.state else {
            return Task::none();
        };
        state.modal = None;

        let steps: Vec<Operation> = steps
            .into_iter()
            .filter(|step| !state.operation_queue.contains(step))
            .collect();
        for step in &steps {
            state.operation_queue.enqueue(*step);
        }
        if steps.len() > 1 && state.batch.is_none() {
            state.batch = Some(Batch::new(label, steps));
        }

        self.process_next_operation()
    }

    pub(super) fn process_next_operation(&mut self) -> Task<Message> {
        let AppState::Main(state) = &mut self.state else {
            return Task::none();
        };
        let (installs, exclusive) = state.operation_queue.drain_next();

        let mut tasks: Vec<Task<Message>> = installs
            .into_iter()
            .map(|version| start_install(state, version))
            .collect();
        match exclusive {
            Some(Operation::Uninstall { version }) => tasks.push(start_uninstall(state, version)),
            Some(Operation::SetDefault { version }) => {
                tasks.push(start_set_default(state, version));
            }
            Some(Operation::Install { .. }) | None => {}
        }
        Task::batch(tasks)
    }

    pub(super) fn handle_install_progress(
        &mut self,
        version: NodeVersion,
        progress: versi_backend::InstallProgress,
    ) {
        if let AppState::Main(state) = &mut self.state
            && state.operation_queue.has_active_install(version)
        {
            state.install_progress.insert(version, progress);
        }
    }

    /// Records the outcome of `operation`, then starts whatever is next and reloads the list.
    pub(super) fn handle_operation_complete(
        &mut self,
        operation: Operation,
        result: Result<(), AppError>,
    ) -> Task<Message> {
        if let AppState::Main(state) = &mut self.state {
            match operation {
                Operation::Install { version } => {
                    state.operation_queue.remove_completed_install(version);
                    state.install_progress.remove(&version);
                }
                Operation::Uninstall { .. } | Operation::SetDefault { .. } => {
                    state.operation_queue.complete_exclusive();
                }
            }

            let in_batch = state
                .batch
                .as_mut()
                .is_some_and(|batch| batch.finish(&operation));
            let mut skipped = 0;
            if in_batch && result.is_err() {
                if let Some(batch) = state.batch.take() {
                    skipped = state
                        .operation_queue
                        .remove_pending_matching(|pending| batch.remaining.contains(pending))
                        .len();
                }
            } else if state
                .batch
                .as_ref()
                .is_some_and(|batch| batch.remaining.is_empty())
            {
                state.batch = None;
            }

            if let Err(error) = result {
                let action = match operation {
                    Operation::Install { version } => format!("install {version}"),
                    Operation::Uninstall { version } => format!("uninstall {version}"),
                    Operation::SetDefault { version } => format!("set {version} as default"),
                };
                let skipped = if skipped > 0 {
                    format!(" The remaining {skipped} steps were skipped.")
                } else {
                    String::new()
                };
                state.report_error(format!("Failed to {action}: {error}.{skipped}"));
            }
        }

        Task::batch([
            self.process_next_operation(),
            self.handle_refresh_environment(),
        ])
    }
}

fn start_install(state: &mut MainState, version: NodeVersion) -> Task<Message> {
    state.operation_queue.start_install(version);
    state.install_progress.remove(&version);
    let backend = state.backend.clone();

    Task::run(
        iced::stream::channel(
            32,
            move |mut sender: iced::futures::channel::mpsc::Sender<Message>| async move {
                let (progress_tx, mut progress_rx) = tokio::sync::mpsc::channel(64);
                let version_text = version.to_string();

                let install = tokio::spawn(async move {
                    run_with_timeout(
                        INSTALL_TIMEOUT,
                        "Installation",
                        backend.install(&version_text, progress_tx),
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
                let _ = sender
                    .send(Message::InstallComplete { version, result })
                    .await;
            },
        ),
        std::convert::identity,
    )
}

fn start_uninstall(state: &mut MainState, version: NodeVersion) -> Task<Message> {
    state
        .operation_queue
        .start_exclusive(Operation::Uninstall { version });
    let backend = state.backend.clone();

    Task::perform(
        async move {
            run_with_timeout(
                EXCLUSIVE_TIMEOUT,
                "Uninstall",
                backend.uninstall(&version.to_string()),
                |error| AppError::operation_failed("Uninstall", error),
            )
            .await
        },
        move |result| Message::UninstallComplete { version, result },
    )
}

fn start_set_default(state: &mut MainState, version: NodeVersion) -> Task<Message> {
    state
        .operation_queue
        .start_exclusive(Operation::SetDefault { version });
    let backend = state.backend.clone();

    Task::perform(
        async move {
            run_with_timeout(
                EXCLUSIVE_TIMEOUT,
                "Set default",
                backend.set_default(&version.to_string()),
                |error| AppError::operation_failed("Set default", error),
            )
            .await
        },
        move |result| Message::DefaultChanged { version, result },
    )
}

#[cfg(test)]
mod tests {
    use super::super::test_app;
    use super::*;
    use crate::test_fixtures::installed;

    fn version(text: &str) -> NodeVersion {
        text.parse().expect("test version should parse")
    }

    fn failure() -> Result<(), AppError> {
        Err(AppError::operation_failed("Install", "boom"))
    }

    #[test]
    fn installs_start_together_and_exclusive_operations_wait_for_them() {
        let mut app = test_app();
        let (a, b) = (version("v22.1.0"), version("v20.1.0"));

        let _ = app.handle_start_install(a);
        let _ = app.handle_start_install(b);
        let _ = app.handle_set_default(a);

        let queue = &app.main_state().operation_queue;
        assert_eq!(queue.active_installs.len(), 2);
        assert!(queue.exclusive_op.is_none());

        let _ = app.handle_operation_complete(Operation::Install { version: a }, Ok(()));
        assert!(app.main_state().operation_queue.exclusive_op.is_none());

        let _ = app.handle_operation_complete(Operation::Install { version: b }, Ok(()));
        assert_eq!(
            app.main_state().operation_queue.exclusive_op,
            Some(Operation::SetDefault { version: a })
        );
    }

    #[test]
    fn uninstalling_the_default_version_asks_first() {
        let mut app = test_app();
        app.main_state_mut()
            .env
            .update_versions(vec![installed("v22.1.0", true)]);

        let _ = app.handle_request_uninstall(version("v22.1.0"));
        assert!(matches!(
            app.main_state().modal,
            Some(Modal::ConfirmRemove { .. })
        ));
        assert!(app.main_state().operation_queue.exclusive_op.is_none());

        let _ = app.handle_confirm_remove();
        assert_eq!(
            app.main_state().operation_queue.exclusive_op,
            Some(Operation::Uninstall {
                version: version("v22.1.0")
            })
        );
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

        let _ = app.run_steps("Updating", steps);
        assert!(app.main_state().batch.is_some());

        let _ = app.handle_operation_complete(Operation::Install { version: new }, failure());

        let state = app.main_state();
        assert!(state.batch.is_none());
        assert!(state.operation_queue.pending.is_empty());
        assert!(state.operation_queue.exclusive_op.is_none());
        assert_eq!(state.toasts.len(), 1);
    }

    #[test]
    fn a_batch_runs_to_completion_in_order() {
        let mut app = test_app();
        let new = version("v22.8.0");
        let old = version("v22.3.0");

        let _ = app.run_steps(
            "Updating",
            vec![
                Operation::Install { version: new },
                Operation::SetDefault { version: new },
                Operation::Uninstall { version: old },
            ],
        );
        let _ = app.handle_operation_complete(Operation::Install { version: new }, Ok(()));
        assert_eq!(
            app.main_state().operation_queue.exclusive_op,
            Some(Operation::SetDefault { version: new })
        );
        let _ = app.handle_operation_complete(Operation::SetDefault { version: new }, Ok(()));
        assert_eq!(
            app.main_state().operation_queue.exclusive_op,
            Some(Operation::Uninstall { version: old })
        );
        let _ = app.handle_operation_complete(Operation::Uninstall { version: old }, Ok(()));

        assert!(app.main_state().batch.is_none());
    }

    #[test]
    fn cancelling_a_batch_drops_only_its_pending_steps() {
        let mut app = test_app();
        let (new, old, other) = (version("v22.8.0"), version("v22.3.0"), version("v18.0.0"));

        let _ = app.run_steps(
            "Updating",
            vec![
                Operation::Install { version: new },
                Operation::Uninstall { version: old },
            ],
        );
        let _ = app.handle_request_uninstall(other);

        app.handle_cancel_batch();

        let state = app.main_state();
        assert!(state.batch.is_none());
        assert_eq!(state.operation_queue.active_installs.len(), 1);
        assert_eq!(
            state.operation_queue.pending,
            [Operation::Uninstall { version: other }]
        );
    }
}
