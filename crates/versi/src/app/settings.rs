//! Saving the settings, and the side effects of changing them.

use std::path::PathBuf;

use iced::Task;

use crate::backend_kind::BackendKind;
use crate::message::Message;
use crate::settings::{AppUpdateBehavior, TrayBehavior};
use crate::state::AppState;

use super::{Versi, platform};

impl Versi {
    /// Saves the settings off the UI thread; rapid changes are written once.
    pub(super) fn save_settings(&self) {
        self.settings_saver.save_later(self.settings.clone());
    }

    pub(super) fn save_settings_now(&self) {
        self.settings_saver.save_now(self.settings.clone());
    }

    /// Switches to `kind` when it is installed; otherwise it is only remembered. A switch the
    /// main state does not allow now changes nothing.
    pub(super) fn handle_preferred_backend_changed(&mut self, kind: BackendKind) -> Task<Message> {
        let mut switches = false;
        if let AppState::Main(state) = &self.state
            && state.detected_backends.contains(&kind)
            && state.backend_kind != kind
        {
            if !state.can_switch_backend() {
                return Task::none();
            }
            switches = true;
        }

        self.settings.preferred_backend = Some(kind);
        self.save_settings();

        if switches {
            self.reinitialize()
        } else {
            Task::none()
        }
    }

    pub(super) fn handle_app_update_behavior_changed(
        &mut self,
        behavior: AppUpdateBehavior,
    ) -> Task<Message> {
        self.settings.app_update_behavior = behavior;
        self.save_settings();

        if behavior == AppUpdateBehavior::DoNotCheck {
            self.app_update.offer(None);
            self.app_update_check.cancel();
            return Task::none();
        }

        self.check_for_app_update()
    }

    /// Changes the tray and launch at login together, or, when the system refuses the latter,
    /// neither.
    pub(super) fn handle_tray_behavior_changed(
        &mut self,
        mut behavior: TrayBehavior,
    ) -> Task<Message> {
        let old_behavior = self.settings.tray_behavior;
        let login_entry = &self.paths.login_entry;

        let changed = match (old_behavior, behavior) {
            (
                TrayBehavior::AlwaysRunning {
                    launch_at_login: old,
                },
                TrayBehavior::AlwaysRunning { launch_at_login },
            ) if launch_at_login != old => {
                platform::set_launch_at_login(login_entry, launch_at_login)
            }
            // Only unticking the box removes an entry the desktop made.
            (
                TrayBehavior::AlwaysRunning {
                    launch_at_login: true,
                },
                TrayBehavior::WhenWindowOpen | TrayBehavior::Disabled,
            ) if platform::is_own_login_entry(login_entry) => {
                platform::set_launch_at_login(login_entry, false)
            }
            (
                TrayBehavior::WhenWindowOpen | TrayBehavior::Disabled,
                TrayBehavior::AlwaysRunning { .. },
            ) => {
                behavior = TrayBehavior::AlwaysRunning {
                    launch_at_login: platform::launches_at_login(login_entry),
                };
                Ok(())
            }
            _ => Ok(()),
        };
        if let Err(error) = changed {
            log::error!("Failed to set launch at login: {error}");
            if let AppState::Main(state) = &mut self.state {
                let change = if behavior.launches_at_login() {
                    "on"
                } else {
                    "off"
                };
                state.report_error(format!(
                    "Nothing was changed: could not turn {change} launch at login: {error}."
                ));
            }
            return Task::none();
        }

        self.settings.tray_behavior = behavior;
        self.save_settings();

        if behavior == TrayBehavior::Disabled {
            return self.stop_tray();
        }
        if old_behavior == TrayBehavior::Disabled {
            return self.start_tray(false);
        }
        Task::none()
    }

    pub(super) fn load_log_file_size(&self) -> Task<Message> {
        let log_path = self.paths.log_file();
        Task::perform(
            async move { std::fs::metadata(&log_path).ok().map(|m| m.len()) },
            Message::LogFileStatsLoaded,
        )
    }

    pub(super) fn clear_log_file(&self) -> Task<Message> {
        let log_path = self.paths.log_file();
        Task::perform(
            async move {
                if log_path.exists() {
                    let _ = std::fs::write(&log_path, "");
                }
                std::fs::metadata(&log_path).ok().map(|m| m.len())
            },
            Message::LogFileStatsLoaded,
        )
    }

    pub(super) fn reveal_log_file(&self) -> Task<Message> {
        reveal(self.paths.log_file())
    }

    pub(super) fn reveal_settings_file(&self) -> Task<Message> {
        self.save_settings_now();
        reveal(self.paths.settings_file())
    }
}

fn reveal(path: PathBuf) -> Task<Message> {
    Task::future(async move { platform::reveal_in_file_manager(&path) }).discard()
}

#[cfg(test)]
mod tests {
    use versi_backend::{DetectedBackend, NodeVersion};

    use super::super::test_app;
    use super::*;
    use crate::message::InitResult;
    use crate::state::Operation;

    const FNM_AND_NVM: [BackendKind; 2] = [BackendKind::Fnm, BackendKind::Nvm];

    /// An app on fnm, with nvm installed too.
    fn app_on_fnm() -> Versi {
        let mut app = test_app();
        app.main_state_mut().detected_backends = FNM_AND_NVM.to_vec();
        app
    }

    /// Chooses nvm and, if that starts the app over, lets the detection finish.
    fn choose_nvm(app: &mut Versi) {
        let _ = app.update(Message::PreferredBackendChanged(BackendKind::Nvm));
        if matches!(app.state, AppState::Loading) {
            let nvm = DetectedBackend {
                version: None,
                manager: BackendKind::Nvm.provider().default_manager(),
            };
            let _ = app.update(Message::Initialized(Box::new(InitResult {
                backend: Some((BackendKind::Nvm, nvm)),
                detected_backends: FNM_AND_NVM.to_vec(),
            })));
        }
    }

    #[test]
    fn switching_the_backend_is_refused_until_nothing_is_queued_or_running() {
        let mut app = app_on_fnm();
        let steps = [18, 20].map(|major| NodeVersion::new(major, 0, 0));
        for version in steps {
            let _ = app.update(Message::RequestUninstall(version));
        }

        for version in steps {
            choose_nvm(&mut app);

            let operation = Operation::Uninstall { version };
            let state = app.main_state();
            assert_eq!(state.backend_kind, BackendKind::Fnm);
            assert_eq!(
                state.operation_queue.active_operation_for(version),
                Some(operation)
            );
            assert_eq!(app.settings.preferred_backend, None);

            let _ = app.update(Message::OperationComplete {
                operation,
                result: Ok(()),
            });
        }

        choose_nvm(&mut app);
        assert_eq!(app.main_state().backend_kind, BackendKind::Nvm);
        assert_eq!(app.settings.preferred_backend, Some(BackendKind::Nvm));
    }

    #[test]
    fn an_exclusive_operation_waits_for_every_install_despite_an_attempted_switch() {
        let mut app = app_on_fnm();
        let version = NodeVersion::new(22, 1, 0);
        let other = NodeVersion::new(18, 0, 0);

        let mut installs = app.update(Message::StartInstall(version)).units();
        choose_nvm(&mut app);
        installs += app.update(Message::StartInstall(version)).units();
        let _ = app.update(Message::RequestUninstall(other));

        let _ = app.update(Message::OperationComplete {
            operation: Operation::Install { version },
            result: Ok(()),
        });
        installs -= 1;

        let queue = &app.main_state().operation_queue;
        let uninstalling = queue.active_operation_for(other).is_some();
        assert_eq!(
            uninstalling,
            installs == 0,
            "uninstalling: {uninstalling}, installs still running: {installs}"
        );
    }

    #[test]
    fn a_choice_that_does_not_switch_is_remembered_while_an_operation_runs() {
        let mut app = app_on_fnm();
        let version = NodeVersion::new(22, 1, 0);
        let _ = app.update(Message::StartInstall(version));

        for kind in [BackendKind::Pnpm, BackendKind::Fnm] {
            let _ = app.update(Message::PreferredBackendChanged(kind));

            assert_eq!(app.settings.preferred_backend, Some(kind));
            let state = app.main_state();
            assert_eq!(state.backend_kind, BackendKind::Fnm);
            assert_eq!(
                state.operation_queue.active_operation_for(version),
                Some(Operation::Install { version })
            );
        }
    }
}
