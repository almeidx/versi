//! Keyboard shortcuts: what each key does, and how the shortcut list describes it.

use iced::keyboard::key::Named;
use iced::keyboard::{Key, Modifiers};

use crate::message::Message;
use crate::state::Page;

pub enum Trigger {
    /// A character with the platform's command modifier held.
    Command(&'static str),
    Named(Named),
    Character(&'static str),
}

pub struct Shortcut {
    pub trigger: Trigger,
    /// Shown in the shortcut list; `None` for an alias of another shortcut.
    pub description: Option<&'static str>,
    /// Whether it fires even when a focused text field used the key press. The search field
    /// submits Enter itself, and text fields own Delete and typed characters.
    global: bool,
    message: fn() -> Message,
}

pub const SHORTCUTS: &[Shortcut] = &[
    Shortcut {
        trigger: Trigger::Command("k"),
        description: Some("Search versions"),
        global: true,
        message: || Message::FocusSearch,
    },
    Shortcut {
        trigger: Trigger::Command("f"),
        description: None,
        global: true,
        message: || Message::FocusSearch,
    },
    Shortcut {
        trigger: Trigger::Command("r"),
        description: Some("Refresh"),
        global: true,
        message: || Message::RefreshEnvironment,
    },
    Shortcut {
        trigger: Trigger::Command("u"),
        description: Some("Update all"),
        global: true,
        message: || Message::OpenUpdateAll,
    },
    Shortcut {
        trigger: Trigger::Command(","),
        description: Some("Settings"),
        global: true,
        message: || Message::Navigate(Page::Settings),
    },
    Shortcut {
        trigger: Trigger::Command("w"),
        description: Some("Close window"),
        global: true,
        message: || Message::CloseWindow,
    },
    Shortcut {
        trigger: Trigger::Named(Named::ArrowUp),
        description: Some("Select previous version"),
        global: true,
        message: || Message::SelectPreviousVersion,
    },
    Shortcut {
        trigger: Trigger::Named(Named::ArrowDown),
        description: Some("Select next version"),
        global: true,
        message: || Message::SelectNextVersion,
    },
    Shortcut {
        trigger: Trigger::Named(Named::Enter),
        description: Some("Install, or set as default"),
        global: false,
        message: || Message::ActivateSelectedVersion,
    },
    Shortcut {
        trigger: Trigger::Named(Named::Delete),
        description: Some("Uninstall selected version"),
        global: false,
        message: || Message::UninstallSelectedVersion,
    },
    Shortcut {
        trigger: Trigger::Named(Named::Escape),
        description: Some("Close dialog, return to Versions, clear search"),
        global: true,
        message: || Message::Dismiss,
    },
    Shortcut {
        trigger: Trigger::Character("?"),
        description: Some("Show this list"),
        global: false,
        message: || Message::ShowKeyboardShortcuts,
    },
];

impl Trigger {
    fn matches(&self, key: &Key, modifiers: Modifiers) -> bool {
        match (self, key) {
            (Self::Command(character), Key::Character(pressed)) => {
                modifiers.command() && pressed.to_ascii_lowercase() == *character
            }
            (Self::Named(named), Key::Named(pressed)) => !modifiers.command() && named == pressed,
            (Self::Character(character), Key::Character(pressed)) => {
                !modifiers.command() && pressed.as_str() == *character
            }
            _ => false,
        }
    }

    /// The keys as the shortcut list shows them.
    pub fn label(&self) -> String {
        match self {
            Self::Command(character) => {
                let modifier = if Modifiers::COMMAND == Modifiers::LOGO {
                    "\u{2318}"
                } else {
                    "Ctrl+"
                };
                format!("{modifier}{}", character.to_uppercase())
            }
            Self::Named(Named::ArrowUp) => "\u{2191}".to_string(),
            Self::Named(Named::ArrowDown) => "\u{2193}".to_string(),
            Self::Named(Named::Escape) => "Esc".to_string(),
            Self::Named(named) => format!("{named:?}"),
            Self::Character(character) => (*character).to_string(),
        }
    }
}

/// The message for a key press. `captured` is whether a focused widget already used it.
pub fn message_for(key: &Key, modifiers: Modifiers, captured: bool) -> Option<Message> {
    SHORTCUTS
        .iter()
        .find(|shortcut| (shortcut.global || !captured) && shortcut.trigger.matches(key, modifiers))
        .map(|shortcut| (shortcut.message)())
}

#[cfg(test)]
mod tests {
    use iced::keyboard::key::Named;
    use iced::keyboard::{Key, Modifiers};

    use super::message_for;
    use crate::message::Message;

    #[test]
    fn keys_typed_into_the_search_field_do_not_trigger_list_actions() {
        let none = Modifiers::empty();
        for key in [
            Key::Named(Named::Enter),
            Key::Named(Named::Delete),
            Key::Character("?".into()),
        ] {
            assert!(message_for(&key, none, false).is_some());
            assert!(message_for(&key, none, true).is_none());
        }

        assert!(matches!(
            message_for(&Key::Named(Named::ArrowDown), none, true),
            Some(Message::SelectNextVersion)
        ));
        assert!(matches!(
            message_for(&Key::Named(Named::Escape), none, true),
            Some(Message::Dismiss)
        ));
        assert!(matches!(
            message_for(&Key::Character("K".into()), Modifiers::COMMAND, true),
            Some(Message::FocusSearch)
        ));
        assert!(message_for(&Key::Character("k".into()), none, false).is_none());
    }
}
