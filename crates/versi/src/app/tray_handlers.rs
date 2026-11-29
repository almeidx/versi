use iced::Task;

use crate::message::Message;
use crate::state::{AppState, Page};
use crate::tray::{self, TrayMessage};

use super::Versi;

impl Versi {
    /// Create the tray icon. Only now is it known whether there is a tray to start minimized
    /// to.
    pub(super) fn handle_init_tray(&mut self) -> Task<Message> {
        match tray::init_tray(self.settings.tray_behavior) {
            Ok(()) => {
                self.refresh_tray();
                if self.settings.start_minimized && tray::is_tray_active() {
                    return self.hide_window();
                }
            }
            Err(e) => log::warn!("Failed to initialize tray icon: {e}"),
        }
        Task::none()
    }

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

    /// Call whenever the installed versions or the window's visibility change.
    pub(super) fn refresh_tray(&self) {
        let installed = match &self.state {
            AppState::Main(state) => state.env.installed_versions.as_slice(),
            _ => &[],
        };
        tray::refresh(installed, self.window_visible, &self.title());
    }
}
