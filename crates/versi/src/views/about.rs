use iced::Element;
use iced::widget::{column, row, text};

use crate::backend_kind::BackendKind;
use crate::message::Message;
use crate::state::MainState;

use super::widgets::{self, external_link, heading, muted};

pub fn view(state: &MainState) -> Element<'_, Message> {
    let detected = state
        .detected_backends
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    let repo = format!("https://github.com/{}", versi_core::GITHUB_REPO);
    let backend_links = BackendKind::ALL.map(|kind| {
        external_link(
            kind.as_str(),
            &format!("https://github.com/{}", kind.provider().release_repo()),
        )
    });

    widgets::page(
        "About",
        column![
            column![
                heading("Versi").size(22),
                muted(format!("Version {}", env!("CARGO_PKG_VERSION"))),
                text("A native GUI for managing Node.js versions."),
            ]
            .spacing(4),
            row![
                external_link("GitHub", &repo),
                external_link("Releases", &format!("{repo}/releases")),
                external_link(
                    concat!("License (", env!("CARGO_PKG_LICENSE"), ")"),
                    &format!("{repo}/blob/main/LICENSE"),
                ),
            ]
            .spacing(16),
            column![
                heading("Version managers"),
                text(format!(
                    "Versi drives a version manager installed on your system. Using {}; detected: {detected}.",
                    state.backend_kind
                )),
                row(backend_links).spacing(16),
            ]
            .spacing(6),
            widgets::link("Keyboard shortcuts", Message::ShowKeyboardShortcuts),
        ]
        .spacing(20)
        .max_width(560),
    )
}
