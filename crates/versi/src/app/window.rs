//! Window lifecycle: open, close, hide-to-tray, and geometry persistence.

use log::info;

use iced::window::{Event, Id, Position, Settings};
use iced::{Point, Size, Task};

use crate::message::Message;
use crate::settings::TrayBehavior;
use crate::state::AppState;
use crate::tray;

use super::Versi;
use super::platform;

const DEFAULT_SIZE: Size = Size::new(900.0, 620.0);
const MIN_SIZE: Size = Size::new(720.0, 420.0);

fn window_settings(size: Option<Size>, position: Option<Point>) -> Settings {
    Settings {
        size: size.unwrap_or(DEFAULT_SIZE),
        position: position.map_or(Position::Default, Position::Specific),
        min_size: Some(MIN_SIZE),
        icon: iced::window::icon::from_file_data(
            include_bytes!("../../../../assets/logo.png"),
            None,
        )
        .ok(),
        exit_on_close_request: false,
        platform_specific: platform::window_settings(),
        ..Default::default()
    }
}

impl Versi {
    pub(super) fn handle_window_event(&mut self, event: &Event) -> Task<Message> {
        match event {
            Event::CloseRequested => return self.handle_window_close(),
            Event::Resized(size) => self.window_size = Some(*size),
            Event::Moved(point) => self.window_position = Some(*point),
            _ => {}
        }
        Task::none()
    }

    pub(super) fn handle_window_close(&mut self) -> Task<Message> {
        self.save_window_geometry();
        if matches!(
            self.settings.tray_behavior,
            TrayBehavior::AlwaysRunning { .. }
        ) && tray::is_tray_active()
        {
            info!("Window closed: hiding to tray");
            self.hide_window()
        } else {
            info!("Window closed: exiting");
            iced::exit()
        }
    }

    /// Opens a window where the last one was, or brings the one there is to the front.
    pub(super) fn open_window(&mut self) -> Task<Message> {
        let (size, position) = (self.window_size, self.window_position);
        self.window
            .show(self.window_maximized, || window_settings(size, position))
    }

    /// Scrolls the list of the new window to where that of the last one was.
    pub(super) fn handle_window_opened(&mut self, id: Id) -> Task<Message> {
        let opened = self
            .window
            .opened(id, self.window_maximized, self.can_hide_window);
        if !self.window.is_open() {
            return opened;
        }
        let scroll = match &self.state {
            AppState::Main(state) => iced::widget::operation::scroll_to(
                crate::views::versions::LIST_ID,
                state.list_offset,
            ),
            _ => Task::none(),
        };
        Task::batch([opened, scroll])
    }

    /// Shows the window with the installed versions reloaded: they may have changed while it
    /// was hidden.
    pub(super) fn show_window(&mut self) -> Task<Message> {
        platform::set_dock_visible(true);
        let window = self.open_window();
        self.refresh_tray();
        Task::batch([window, self.handle_refresh_environment()])
    }

    /// Hides the window, unless there is no tray icon to show it from again.
    pub(super) fn hide_window(&mut self) -> Task<Message> {
        if !tray::is_tray_active() {
            return Task::none();
        }
        let window = self.window.hide(self.can_hide_window);
        self.refresh_tray();
        platform::set_dock_visible(false);
        window
    }

    fn save_window_geometry(&mut self) {
        if let (Some(size), Some(pos)) = (self.window_size, self.window_position) {
            self.settings.window_geometry = Some(crate::settings::WindowGeometry {
                width: size.width,
                height: size.height,
                x: pos.x,
                y: pos.y,
            });
            self.save_settings_now();
        }
    }
}

#[cfg(test)]
mod tests {
    use iced::widget::scrollable::AbsoluteOffset;
    use iced::window::{Event, Id, Mode};
    use iced_runtime::Action;
    use iced_runtime::window::Action as WindowAction;

    use super::super::{Versi, actions, test_app};
    use crate::message::Message;
    use crate::settings::TrayBehavior;
    use crate::state::WindowState;
    use crate::tray::{TestIcon, TrayMessage};

    const ALWAYS: TrayBehavior = TrayBehavior::AlwaysRunning {
        launch_at_login: false,
    };

    /// An app that keeps running in the tray, with its window open.
    fn app_in_tray(can_hide_window: bool) -> (Versi, TestIcon) {
        let mut app = test_app();
        app.settings.tray_behavior = ALWAYS;
        app.can_hide_window = can_hide_window;
        (app, TestIcon::new())
    }

    fn click(app: &mut Versi, entry: TrayMessage) {
        let _ = app.update(Message::TrayEvent(entry));
    }

    fn window_id(app: &Versi) -> Id {
        match app.window {
            WindowState::Opening(id)
            | WindowState::Abandoned(id)
            | WindowState::Open(id)
            | WindowState::Hidden(id) => id,
            WindowState::Closed => panic!("expected a window"),
        }
    }

    #[test]
    fn a_window_that_can_be_hidden_is_hidden_and_comes_back() {
        let (mut app, _icon) = app_in_tray(true);
        let id = window_id(&app);

        let hide = app.update(Message::TrayEvent(TrayMessage::HideWindow));
        assert!(!app.window.is_showing());
        assert!(matches!(
            actions(hide)[..],
            [
                Action::Window(WindowAction::GetMaximized(..)),
                Action::Window(WindowAction::SetMode(hidden, Mode::Hidden)),
            ] if hidden == id
        ));

        let _ = app.update(Message::WindowMaximized(true));
        let show = app.open_window();
        assert!(app.window.is_open());
        assert!(matches!(
            actions(show)[..],
            [
                Action::Window(WindowAction::SetMode(shown, Mode::Windowed)),
                Action::Window(WindowAction::Minimize(_, false)),
                Action::Window(WindowAction::GainFocus(_)),
                Action::Window(WindowAction::Maximize(_, true)),
            ] if shown == id
        ));
    }

    #[test]
    fn a_window_that_cannot_be_hidden_is_closed_and_a_new_one_opens() {
        let (mut app, _icon) = app_in_tray(false);
        let first = window_id(&app);

        let hide = app.update(Message::TrayEvent(TrayMessage::HideWindow));
        assert!(!app.window.is_showing());
        assert!(matches!(
            actions(hide)[..],
            [
                Action::Window(WindowAction::GetMaximized(..)),
                Action::Window(WindowAction::Close(closed)),
            ] if closed == first
        ));

        let show = app.open_window();
        let second = window_id(&app);
        assert_ne!(first, second);
        assert!(matches!(
            actions(show)[..],
            [Action::Window(WindowAction::Open(opened, ..))] if opened == second
        ));

        let _ = app.update(Message::WindowOpened(second));
        click(&mut app, TrayMessage::ShowWindow);
        assert_eq!(window_id(&app), second);
    }

    #[test]
    fn showing_a_hidden_window_reloads_the_installed_versions() {
        for can_hide in [true, false] {
            let (mut app, _icon) = app_in_tray(can_hide);
            click(&mut app, TrayMessage::HideWindow);
            assert!(!app.main_state().env.load.is_loading());

            click(&mut app, TrayMessage::ShowWindow);

            assert!(app.main_state().env.load.is_loading());
        }
    }

    #[test]
    fn hiding_a_window_that_is_still_opening_takes_effect_once_it_is_open() {
        for (can_hide, shown_again) in [(true, false), (false, false), (true, true), (false, true)]
        {
            let (mut app, _icon) = app_in_tray(can_hide);
            app.window = WindowState::Closed;
            click(&mut app, TrayMessage::ShowWindow);
            let id = window_id(&app);

            click(&mut app, TrayMessage::HideWindow);
            assert!(!app.window.is_showing());
            if shown_again {
                click(&mut app, TrayMessage::ShowWindow);
            }
            let opened = actions(app.update(Message::WindowOpened(id)));

            assert_eq!(app.window.is_open(), shown_again);
            // Asking whether it is maximized would forget that the last window was.
            let only_put_away = matches!(
                opened[..],
                [Action::Window(
                    WindowAction::SetMode(_, Mode::Hidden) | WindowAction::Close(_)
                )]
            );
            assert_eq!(only_put_away, !shown_again);
        }
    }

    #[test]
    fn late_events_of_a_closed_window_do_not_reach_the_next_one() {
        let (mut app, _icon) = app_in_tray(false);
        let first = window_id(&app);
        click(&mut app, TrayMessage::HideWindow);
        click(&mut app, TrayMessage::ShowWindow);

        for event in [
            Event::CloseRequested,
            Event::Resized(iced::Size::new(1.0, 1.0)),
        ] {
            let _ = app.update(Message::WindowEvent(first, event));
        }

        assert!(app.window.is_showing());
        assert_eq!(app.window_size, None);
    }

    #[test]
    fn closing_the_window_exits_unless_the_app_keeps_running_in_the_tray() {
        for (behavior, has_icon, exits) in [
            (ALWAYS, true, false),
            (ALWAYS, false, true),
            (TrayBehavior::WhenWindowOpen, true, true),
            (TrayBehavior::Disabled, false, true),
        ] {
            let mut app = test_app();
            app.settings.tray_behavior = behavior;
            let _icon = has_icon.then(TestIcon::new);
            let id = window_id(&app);

            let close = app.update(Message::WindowEvent(id, Event::CloseRequested));

            let case = format!("{behavior:?}, icon: {has_icon}");
            assert_eq!(app.window.is_showing(), exits, "{case}");
            let exited = actions(close)
                .iter()
                .any(|action| matches!(action, Action::Exit));
            assert_eq!(exited, exits, "{case}");
        }
    }

    #[test]
    fn the_next_window_does_not_reset_how_far_the_list_was_scrolled() {
        let (mut app, _icon) = app_in_tray(false);
        let scrolled = AbsoluteOffset { x: 0.0, y: 300.0 };
        let _ = app.update(Message::ListScrolled(scrolled));
        click(&mut app, TrayMessage::HideWindow);
        click(&mut app, TrayMessage::ShowWindow);

        let _ = app.update(Message::ListScrolled(AbsoluteOffset::default()));

        assert_eq!(app.main_state().list_offset, scrolled);
    }
}
