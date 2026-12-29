use iced::Task;
use iced::window::{self, Id, Mode, Settings};

use crate::message::Message;

/// The app's window. Where the window system can hide a window, there is one from then on and
/// it is hidden and shown. On Wayland an app can neither hide a window, nor bring back a
/// minimized one, nor find out that the user did, so there hiding closes it and showing opens
/// a new one.
#[derive(Debug, Default)]
pub enum WindowState {
    #[default]
    Closed,
    /// Asked for, but not created yet, and until then it can be neither hidden nor closed.
    Opening(Id),
    /// Hidden while it was opening, which takes effect as soon as it has opened.
    Abandoned(Id),
    Open(Id),
    /// Only where the window system can hide a window.
    Hidden(Id),
}

impl WindowState {
    pub fn is_showing(&self) -> bool {
        matches!(self, Self::Opening(_) | Self::Open(_))
    }

    pub fn is_open(&self) -> bool {
        matches!(self, Self::Open(_))
    }

    /// Whether `id` is the window that is showing, not one hidden or closed earlier whose last
    /// events are still arriving.
    pub fn is_current(&self, id: Id) -> bool {
        matches!(self, Self::Opening(current) | Self::Open(current) if *current == id)
    }

    /// Opens a window, or brings the one there is to the front. `maximized` is whether it was
    /// when it was hidden, which X11 window managers forget.
    pub fn show(&mut self, maximized: bool, settings: impl FnOnce() -> Settings) -> Task<Message> {
        match *self {
            Self::Closed => {
                let (id, open) = window::open(settings());
                *self = Self::Opening(id);
                open.map(Message::WindowOpened)
            }
            Self::Abandoned(id) => {
                *self = Self::Opening(id);
                Task::none()
            }
            Self::Opening(_) => Task::none(),
            Self::Open(id) => bring_to_front(id, false),
            Self::Hidden(id) => {
                *self = Self::Open(id);
                bring_to_front(id, maximized)
            }
        }
    }

    /// `can_hide` is whether the window system can hide a window.
    pub fn hide(&mut self, can_hide: bool) -> Task<Message> {
        match *self {
            Self::Opening(id) => {
                *self = Self::Abandoned(id);
                Task::none()
            }
            Self::Open(id) => {
                let hide = self.put_away(id, can_hide);
                // Not chained: waiting for the answer would let a show overtake the hide.
                Task::batch([window::is_maximized(id).map(Message::WindowMaximized), hide])
            }
            Self::Closed | Self::Abandoned(_) | Self::Hidden(_) => Task::none(),
        }
    }

    fn put_away(&mut self, id: Id, can_hide: bool) -> Task<Message> {
        if can_hide {
            *self = Self::Hidden(id);
            window::set_mode(id, Mode::Hidden)
        } else {
            *self = Self::Closed;
            window::close(id)
        }
    }

    /// The window asked for has been created.
    pub fn opened(&mut self, id: Id, maximized: bool, can_hide: bool) -> Task<Message> {
        match *self {
            Self::Opening(opening) if opening == id => {
                *self = Self::Open(id);
                Task::batch([window::gain_focus(id), maximize(id, maximized)])
            }
            // It never got to be maximized, so asking would forget that the last one was.
            Self::Abandoned(abandoned) if abandoned == id => self.put_away(id, can_hide),
            _ => Task::none(),
        }
    }
}

fn bring_to_front(id: Id, maximized: bool) -> Task<Message> {
    Task::batch([
        window::set_mode(id, Mode::Windowed),
        window::minimize(id, false),
        window::gain_focus(id),
        maximize(id, maximized),
    ])
}

fn maximize(id: Id, maximized: bool) -> Task<Message> {
    if maximized {
        window::maximize(id, true)
    } else {
        Task::none()
    }
}
