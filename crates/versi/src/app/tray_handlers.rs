use iced::Task;

use crate::message::Message;
use crate::settings::TrayBehavior;
use crate::state::{AppState, Page};
use crate::tray::{self, TrayMessage};

use super::{Versi, platform};

impl Versi {
    /// Look for a tray host, off the UI thread, and create the icon when the answer arrives.
    /// `startup` is whether this is the app starting, as opposed to the tray being turned on.
    pub(super) fn start_tray(&mut self, startup: bool) -> Task<Message> {
        if self.settings.tray_behavior == TrayBehavior::Disabled {
            return Task::none();
        }
        self.tray_host_check.start(|request_seq| {
            Task::perform(platform::has_tray_host(), move |available| {
                Message::TrayHostChecked {
                    request_seq,
                    available,
                    startup,
                }
            })
        })
    }

    /// Remove the tray icon, or abandon the look-up that would create it.
    pub(super) fn stop_tray(&mut self) {
        self.tray_host_check.cancel();
        tray::destroy_tray();
    }

    /// Create the tray icon. Only now is it known whether there is a tray to start minimized
    /// to.
    pub(super) fn handle_tray_host_checked(
        &mut self,
        request_seq: u64,
        available: bool,
        startup: bool,
    ) -> Task<Message> {
        let Some(available) = self.tray_host_check.finish(request_seq, Ok(available)) else {
            return Task::none();
        };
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

// No test answers the current look-up with a host: that creates a real icon, which needs a
// display.
#[cfg(test)]
mod tests {
    use super::super::{Versi, test_app};
    use crate::message::Message;
    use crate::settings::TrayBehavior;
    use crate::tray;

    const ALWAYS: TrayBehavior = TrayBehavior::AlwaysRunning {
        launch_at_login: false,
    };

    /// An app looking for a tray host; the request is number 1.
    fn looking_for_host(startup: bool) -> Versi {
        let mut app = test_app();
        app.settings.tray_behavior = ALWAYS;
        app.settings.start_minimized = true;
        let _ = app.start_tray(startup);
        app
    }

    fn answer(app: &mut Versi, available: bool, startup: bool) {
        let _ = app.update(Message::TrayHostChecked {
            request_seq: 1,
            available,
            startup,
        });
    }

    #[test]
    fn launching_with_the_tray_off_does_not_look_for_a_host() {
        let mut app = test_app();
        app.settings.tray_behavior = TrayBehavior::Disabled;

        let _ = app.start_tray(true);

        assert!(!app.tray_host_check.is_loading());
    }

    #[test]
    fn the_startup_answer_is_ignored_once_the_tray_was_turned_off_and_on() {
        let mut app = looking_for_host(true);
        let _ = app.update(Message::TrayBehaviorChanged(TrayBehavior::Disabled));
        let _ = app.update(Message::TrayBehaviorChanged(ALWAYS));

        answer(&mut app, true, true);

        assert!(app.window_visible);
        assert!(!tray::is_tray_active());
        assert!(app.tray_host_check.is_loading());
    }

    #[test]
    fn a_missing_host_is_not_reported_by_a_superseded_look_up() {
        let mut app = looking_for_host(false);
        let _ = app.update(Message::TrayBehaviorChanged(TrayBehavior::Disabled));
        let _ = app.update(Message::TrayBehaviorChanged(ALWAYS));

        answer(&mut app, false, false);

        assert!(app.main_state().notices.is_empty());
    }

    #[test]
    fn turning_the_tray_off_abandons_the_look_up() {
        let mut app = looking_for_host(false);
        let _ = app.update(Message::TrayBehaviorChanged(TrayBehavior::Disabled));
        assert!(!app.tray_host_check.is_loading());

        answer(&mut app, false, false);

        assert!(app.main_state().notices.is_empty());
    }

    #[test]
    fn switching_between_the_settings_with_a_tray_keeps_the_startup_look_up() {
        let mut app = looking_for_host(true);
        let _ = app.update(Message::TrayBehaviorChanged(TrayBehavior::WhenWindowOpen));
        assert!(app.tray_host_check.is_loading());

        answer(&mut app, false, true);

        assert!(!app.tray_host_check.is_loading());
        assert!(app.main_state().notices.is_empty());
    }

    #[test]
    fn a_missing_host_keeps_the_window_and_is_reported_unless_the_app_is_starting() {
        for (startup, reported) in [(true, 0), (false, 1)] {
            let mut app = looking_for_host(startup);

            answer(&mut app, false, startup);

            assert!(app.window_visible);
            assert_eq!(app.main_state().notices.len(), reported);
        }
    }
}
