use std::time::{Duration, Instant};

use versi_backend::NodeVersion;

/// A second click on the selected row within this time opens its details.
const DOUBLE_CLICK: Duration = Duration::from_millis(400);

/// The row that was last clicked or reached with the arrow keys. The row may have left the list
/// since; what keyboard actions apply to is `MainState::selected_version`.
#[derive(Debug, Default)]
pub enum Selection {
    #[default]
    Empty,
    /// Selected, with no click that another one could complete to a double click.
    Settled(NodeVersion),
    /// Selected by a single click; a second one soon after makes it a double click.
    Clicked { version: NodeVersion, at: Instant },
}

impl Selection {
    /// Whether `version`, which has to be one the list shows, is the selected one.
    pub fn is_on(&self, version: NodeVersion) -> bool {
        match *self {
            Self::Empty => false,
            Self::Settled(selected)
            | Self::Clicked {
                version: selected, ..
            } => selected == version,
        }
    }

    /// Selects the clicked row. Returns whether this was the second click of a double click,
    /// which uses up both: the next click starts over.
    pub fn click(&mut self, version: NodeVersion) -> bool {
        let double = matches!(
            *self,
            Self::Clicked { version: clicked, at }
                if clicked == version && at.elapsed() < DOUBLE_CLICK
        );
        *self = if double {
            Self::Settled(version)
        } else {
            Self::Clicked {
                version,
                at: Instant::now(),
            }
        };
        double
    }

    /// Selects a row with the keyboard.
    pub fn move_to(&mut self, version: NodeVersion) {
        *self = Self::Settled(version);
    }

    pub fn clear(&mut self) {
        *self = Self::Empty;
    }
}
