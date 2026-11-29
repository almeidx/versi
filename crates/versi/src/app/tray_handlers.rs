//! System tray event handling.
//!
//! Handles messages: `TrayEvent`, `TrayBehaviorChanged`

use iced::Task;

use crate::message::Message;
use crate::settings::TrayBehavior;
use crate::state::{AppState, Page};
use crate::tray::{self, TrayMessage};

use super::Versi;
use super::platform;

impl Versi {
    pub(super) fn handle_tray_event(&mut self, msg: TrayMessage) -> Task<Message> {
        match msg {
            TrayMessage::HideWindow => self.hide_window(),
            TrayMessage::ToggleWindow if self.window_visible => self.hide_window(),
            TrayMessage::ShowWindow | TrayMessage::ToggleWindow => self.show_window(),
            TrayMessage::ShowContextMenu => {
                self.refresh_tray();
                tray::show_menu();
                Task::none()
            }
            TrayMessage::Quit => iced::exit(),
            _ if !matches!(self.state, AppState::Main(_)) => Task::none(),
            TrayMessage::OpenSettings => {
                Task::batch([self.navigate(Page::Settings), self.show_window()])
            }
            TrayMessage::OpenAbout => Task::batch([self.navigate(Page::About), self.show_window()]),
            TrayMessage::SetDefault(version) => self.handle_set_default(version),
        }
    }

    pub(super) fn handle_tray_behavior_changed(&mut self, behavior: TrayBehavior) -> Task<Message> {
        let old_behavior = self.settings.tray_behavior;
        self.settings.tray_behavior = behavior;

        if behavior != TrayBehavior::AlwaysRunning && self.settings.launch_at_login {
            self.settings.launch_at_login = false;
            if let Err(e) = platform::set_launch_at_login(false) {
                log::error!("Failed to disable launch at login: {e}");
            }
        }

        self.save_settings_with_log();

        if behavior == TrayBehavior::Disabled {
            tray::destroy_tray();
        } else if old_behavior == TrayBehavior::Disabled {
            match tray::init_tray(behavior) {
                Ok(()) => self.refresh_tray(),
                Err(e) => log::error!("Failed to initialize tray: {e}"),
            }
        }

        Task::none()
    }

    /// Call whenever the installed versions or the window's visibility change.
    pub(super) fn refresh_tray(&self) {
        let installed = match &self.state {
            AppState::Main(state) => state.env.installed_versions.as_slice(),
            _ => &[],
        };
        tray::refresh(installed, self.window_visible);
    }
}
