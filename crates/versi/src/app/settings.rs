//! Saving the settings, and the side effects of changing them.

use std::path::PathBuf;

use iced::Task;

use crate::backend_kind::BackendKind;
use crate::message::Message;
use crate::settings::{AppUpdateBehavior, TrayBehavior};
use crate::state::{AppState, AppUpdateState};
use crate::tray;

use super::{Versi, platform};

impl Versi {
    /// Saves the settings off the UI thread; rapid changes are written once.
    pub(super) fn save_settings(&self) {
        self.settings_saver.save_later(self.settings.clone());
    }

    pub(super) fn save_settings_now(&self) {
        self.settings_saver.save_now(self.settings.clone());
    }

    /// Switches to `kind` when it is installed; otherwise it is only remembered.
    pub(super) fn handle_preferred_backend_changed(&mut self, kind: BackendKind) -> Task<Message> {
        self.settings.preferred_backend = Some(kind);
        self.save_settings();

        if let AppState::Main(state) = &self.state
            && state.detected_backends.contains(&kind)
            && state.backend_kind != kind
        {
            return self.reinitialize();
        }
        Task::none()
    }

    pub(super) fn handle_app_update_behavior_changed(
        &mut self,
        behavior: AppUpdateBehavior,
    ) -> Task<Message> {
        self.settings.app_update_behavior = behavior;
        self.save_settings();

        if let AppState::Main(state) = &mut self.state
            && behavior == AppUpdateBehavior::DoNotCheck
        {
            state.app_update = None;
            state.app_update_check.cancel();
            if matches!(state.app_update_state, AppUpdateState::Failed(_)) {
                state.app_update_state = AppUpdateState::Idle;
            }
            return Task::none();
        }

        self.check_for_app_update()
    }

    pub(super) fn handle_tray_behavior_changed(&mut self, behavior: TrayBehavior) {
        let old_behavior = self.settings.tray_behavior;
        self.settings.tray_behavior = behavior;

        if behavior != TrayBehavior::AlwaysRunning && self.settings.launch_at_login {
            self.handle_launch_at_login_toggled(false);
        }

        self.save_settings();

        if behavior == TrayBehavior::Disabled {
            tray::destroy_tray();
        } else if old_behavior == TrayBehavior::Disabled {
            match tray::init_tray(behavior) {
                Ok(()) => self.refresh_tray(),
                Err(e) => log::error!("Failed to initialize tray: {e}"),
            }
        }
    }

    /// The setting follows what the system accepted; a refusal is reported.
    pub(super) fn handle_launch_at_login_toggled(&mut self, enabled: bool) {
        match platform::set_launch_at_login(enabled) {
            Ok(()) => {
                self.settings.launch_at_login = enabled;
                self.save_settings();
            }
            Err(error) => {
                log::error!("Failed to set launch at login: {error}");
                if let AppState::Main(state) = &mut self.state {
                    state.report_error(format!("Failed to change launch at login: {error}."));
                }
            }
        }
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
