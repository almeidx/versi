use iced::Task;

use crate::message::Message;
use crate::settings::TrayBehavior;
use crate::state::{AppState, Page};
use crate::tray::{self, TrayMessage};

use super::{Versi, platform};

impl Versi {
    /// Look for a tray host, off the UI thread, and create the icon when the answer arrives.
    /// `startup` is whether this is the app starting, as opposed to the tray being turned on.
    pub(super) fn start_tray(&self, startup: bool) -> Task<Message> {
        if self.settings.tray_behavior == TrayBehavior::Disabled {
            return Task::none();
        }
        Task::perform(platform::has_tray_host(), move |available| {
            Message::TrayHostChecked { available, startup }
        })
    }

    /// Create the tray icon. Only now is it known whether there is a tray to start minimized
    /// to.
    pub(super) fn handle_tray_host_checked(
        &mut self,
        available: bool,
        startup: bool,
    ) -> Task<Message> {
        if self.settings.tray_behavior == TrayBehavior::Disabled {
            return Task::none();
        }
        let created = if available {
            tray::init_tray().map_err(|error| error.to_string())
        } else {
            Err("no system tray was found".to_string())
        };
        match created {
            Ok(()) => {
                self.refresh_tray();
                if startup && self.settings.start_minimized {
                    return self.hide_window();
                }
            }
            Err(reason) => {
                log::warn!("Tray icon not shown: {reason}");
                if !startup && let AppState::Main(state) = &mut self.state {
                    state.report_error(format!("Could not show the tray icon: {reason}."));
                }
            }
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
