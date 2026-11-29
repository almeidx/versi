//! Modal dialogs: quick-action confirmations, version details and the shortcut list.

use iced::widget::{button, center, column, container, mouse_area, opaque, row, scrollable, text};
use iced::{Alignment, Element, Length};
use versi_backend::NodeVersion;

use crate::message::Message;
use crate::state::{MainState, Modal};
use crate::{plan, theme};

use super::widgets::{self, fill, gap, heading, muted, push};

pub fn overlay<'a>(state: &'a MainState, modal: &'a Modal) -> Element<'a, Message> {
    let content = match modal {
        Modal::UpdateAll { remove_old } => update_all(state, *remove_old),
        Modal::CleanUp { older, end_of_life } => clean_up(state, *older, *end_of_life),
        Modal::ConfirmRemove {
            title,
            note,
            versions,
        } => confirm_remove(title, *note, versions),
        Modal::VersionDetail(version) => version_detail(state, *version),
        Modal::KeyboardShortcuts => keyboard_shortcuts(),
    };

    let dialog = container(content)
        .padding(20)
        .width(theme::DIALOG_WIDTH)
        .style(theme::dialog);

    opaque(
        mouse_area(center(opaque(dialog)).padding(24).style(theme::backdrop))
            .on_press(Message::CloseModal),
    )
}

fn title<'a>(label: impl text::IntoFragment<'a>) -> Element<'a, Message> {
    heading(label).size(theme::TEXT_TITLE).into()
}

fn buttons(confirm: iced::widget::Button<'_, Message>) -> Element<'_, Message> {
    row![
        fill(),
        push("Cancel", Some(Message::CloseModal)).padding([6, 14]),
        confirm.padding([6, 14]),
    ]
    .spacing(8)
    .into()
}

fn confirm_button<'a>(
    label: String,
    on_press: Option<Message>,
    style: fn(&iced::Theme, button::Status) -> button::Style,
) -> iced::widget::Button<'a, Message> {
    button(text(label).size(theme::TEXT_SMALL))
        .on_press_maybe(on_press)
        .style(style)
}

/// A bordered, scrollable list of lines.
fn list(lines: Vec<Element<'_, Message>>) -> Element<'_, Message> {
    container(
        scrollable(
            column(lines)
                .spacing(4)
                .padding([8, 10])
                .width(Length::Fill),
        )
        .style(theme::scroll),
    )
    .max_height(180)
    .style(theme::well)
    .into()
}

fn version_lines<'a>(versions: &[NodeVersion]) -> Vec<Element<'a, Message>> {
    versions
        .iter()
        .map(|version| text(version.to_string()).size(theme::TEXT_SMALL).into())
        .collect()
}

fn count(versions: usize) -> String {
    if versions == 1 {
        "1 version".to_string()
    } else {
        format!("{versions} versions")
    }
}

fn update_all(state: &MainState, remove_old: bool) -> Element<'_, Message> {
    let installed = &state.env.installed_versions;
    let updates = plan::updates(installed, &state.available_versions.latest_by_major);
    let steps = plan::update_steps(installed, &updates, remove_old);

    let lines = updates
        .iter()
        .map(|update| {
            row![
                text(format!("Node {}", update.to.major))
                    .size(theme::TEXT_SMALL)
                    .width(70),
                muted(format!("{} \u{2192}", update.from)),
                text(update.to.to_string()).size(theme::TEXT_SMALL),
            ]
            .spacing(6)
            .into()
        })
        .collect();

    let mut content = column![
        title("Update all release lines?"),
        text("The newest release of each installed major will be installed:"),
        list(lines),
    ]
    .spacing(10);

    let new_default = steps.iter().find_map(|step| match step {
        crate::state::Operation::SetDefault { version } => Some(*version),
        _ => None,
    });
    if let Some(version) = new_default {
        content = content.push(muted(format!("The default version becomes {version}.")));
    }

    content = content.push(widgets::check(
        "Remove the versions they replace",
        remove_old,
        Some(Message::UpdateAllRemoveOldToggled),
    ));
    if remove_old {
        let removed: Vec<String> = steps
            .iter()
            .filter_map(|step| match step {
                crate::state::Operation::Uninstall { version } => Some(version.to_string()),
                _ => None,
            })
            .collect();
        content = content.push(muted(format!("Removes {}.", removed.join(", "))));
    }

    content
        .push(gap(4.0))
        .push(buttons(confirm_button(
            format!("Update {}", count(updates.len())),
            (!updates.is_empty()).then_some(Message::ConfirmUpdateAll),
            theme::primary,
        )))
        .into()
}

fn clean_up(state: &MainState, older: bool, end_of_life: bool) -> Element<'_, Message> {
    let versions = plan::cleanup(
        &state.env.installed_versions,
        state.available_versions.schedule.as_ref(),
        older,
        end_of_life,
    );

    let mut content = column![
        title("Clean up installed versions"),
        widgets::check(
            "Older versions (keep the newest of each major)",
            older,
            Some(Message::CleanUpOlderToggled),
        ),
        widgets::check(
            "End-of-life versions",
            end_of_life,
            Some(Message::CleanUpEndOfLifeToggled),
        ),
    ]
    .spacing(10);

    if versions.is_empty() {
        content = content.push(muted("Nothing to remove."));
    } else {
        content = content
            .push(text(format!("Removes {}:", count(versions.len()))))
            .push(list(version_lines(&versions)));
    }
    if let Some(default) = state.env.default_version {
        content = content.push(muted(format!(
            "The default version ({default}) is always kept."
        )));
    }

    content
        .push(gap(4.0))
        .push(buttons(confirm_button(
            format!("Remove {}", count(versions.len())),
            (!versions.is_empty()).then_some(Message::ConfirmCleanUp),
            theme::destructive,
        )))
        .into()
}

fn confirm_remove<'a>(
    heading: &'a str,
    note: Option<&'a str>,
    versions: &[NodeVersion],
) -> Element<'a, Message> {
    let mut content = column![title(heading)].spacing(10);
    if let Some(note) = note {
        content = content.push(text(note));
    }
    content
        .push(list(version_lines(versions)))
        .push(gap(4.0))
        .push(buttons(confirm_button(
            format!("Remove {}", count(versions.len())),
            Some(Message::ConfirmRemove),
            theme::destructive,
        )))
        .into()
}

fn version_detail(state: &MainState, version: NodeVersion) -> Element<'_, Message> {
    let remote = &state.available_versions;
    let meta = remote
        .metadata
        .as_ref()
        .and_then(|metadata| metadata.get(&version.to_string()));

    let fact = |label: &'static str, value: String| -> Element<'_, Message> {
        row![muted(label).width(80), text(value).size(theme::TEXT_SMALL)].into()
    };

    let mut facts = column![].spacing(4);
    if let Some(codename) = remote.lts_by_version.get(&version) {
        facts = facts.push(fact("LTS", codename.clone()));
    }
    if let Some(phase) = plan::phase(remote.schedule.as_ref(), version.major) {
        facts = facts.push(fact("Release line", phase.label().to_string()));
    }
    if let Some(meta) = meta {
        facts = facts.push(fact("Released", meta.date.clone()));
        if meta.security {
            facts = facts.push(fact("Type", "Security release".to_string()));
        }
        for (label, value) in [
            ("npm", &meta.npm),
            ("V8", &meta.v8),
            ("OpenSSL", &meta.openssl),
        ] {
            if let Some(value) = value {
                facts = facts.push(fact(label, value.clone()));
            }
        }
    }

    let mut content = column![title(format!("Node {version}")), facts].spacing(12);

    if let Some(finding) = state.security_findings.get(&version) {
        let mut section = column![heading("Security").style(theme::danger_text)].spacing(8);
        if finding.is_eol {
            section = section.push(
                text("This release line is end-of-life and no longer receives security fixes.")
                    .size(theme::TEXT_SMALL)
                    .style(theme::warning_text),
            );
        }
        for id in &finding.advisory_ids {
            let advisory = remote
                .security_advisories
                .as_ref()
                .and_then(|advisories| advisories.get(id));
            section = section.push(advisory_view(id, advisory));
        }
        content = content.push(
            container(scrollable(section.width(Length::Fill)).style(theme::scroll)).max_height(260),
        );
    }

    content
        .push(gap(4.0))
        .push(
            row![
                widgets::link("Open changelog", Message::OpenChangelog(version)),
                fill(),
                push("Close", Some(Message::CloseModal)).padding([6, 14]),
            ]
            .align_y(Alignment::Center),
        )
        .into()
}

fn advisory_view<'a>(
    id: &'a str,
    advisory: Option<&'a versi_core::SecurityAdvisory>,
) -> Element<'a, Message> {
    let Some(advisory) = advisory else {
        return text(format!("NSWG-COR-{id}"))
            .size(theme::TEXT_SMALL)
            .into();
    };

    let name = if advisory.cve.is_empty() {
        format!("NSWG-COR-{id}")
    } else {
        advisory.cve.join(", ")
    };
    let name = if advisory.severity.is_empty() {
        name
    } else {
        format!("{name} ({})", advisory.severity)
    };

    let mut lines = column![text(name).size(theme::TEXT_SMALL).font(widgets::SEMIBOLD)].spacing(2);
    if !advisory.description.is_empty() {
        lines = lines.push(text(&advisory.description).size(theme::TEXT_SMALL));
    }
    if !advisory.patched.is_empty() {
        lines = lines.push(muted(format!("Fixed in {}", advisory.patched)));
    }
    if !advisory.reference.is_empty() {
        lines = lines.push(widgets::external_link("Advisory", &advisory.reference));
    }
    lines.into()
}

fn keyboard_shortcuts<'a>() -> Element<'a, Message> {
    #[cfg(target_os = "macos")]
    const MOD: &str = "\u{2318}";
    #[cfg(not(target_os = "macos"))]
    const MOD: &str = "Ctrl+";

    let shortcuts = [
        (format!("{MOD}K"), "Search versions"),
        (format!("{MOD}R"), "Refresh"),
        (format!("{MOD}U"), "Update all"),
        (format!("{MOD},"), "Settings"),
        (format!("{MOD}W"), "Close window"),
        ("\u{2191} / \u{2193}".to_string(), "Select version"),
        ("Enter".to_string(), "Install, or set as default"),
        ("Delete".to_string(), "Uninstall selected version"),
        ("Esc".to_string(), "Close dialog, clear search"),
        ("?".to_string(), "Show this list"),
    ];

    let rows = shortcuts.into_iter().map(|(key, action)| {
        row![
            container(
                container(text(key).size(theme::TEXT_SMALL))
                    .padding([1, 6])
                    .style(theme::key_cap)
            )
            .width(90),
            text(action),
        ]
        .align_y(Alignment::Center)
        .into()
    });

    column![
        title("Keyboard shortcuts"),
        column(rows).spacing(6),
        gap(4.0),
        row![
            fill(),
            push("Close", Some(Message::CloseModal)).padding([6, 14])
        ],
    ]
    .spacing(12)
    .into()
}
