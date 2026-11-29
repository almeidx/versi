//! Small building blocks shared by every page.

use iced::widget::{Space, button, checkbox, column, container, row, text, tooltip};
use iced::{Alignment, Element, Font, Length, font};

use crate::icon;
use crate::message::Message;
use crate::theme;

pub const SEMIBOLD: Font = Font {
    weight: font::Weight::Semibold,
    ..Font::DEFAULT
};

pub fn fill() -> Space {
    Space::new().width(Length::Fill)
}

pub fn gap(height: f32) -> Space {
    Space::new().height(height)
}

pub fn horizontal_line<'a>() -> Element<'a, Message> {
    container(Space::new())
        .width(Length::Fill)
        .height(1)
        .style(theme::separator)
        .into()
}

pub fn vertical_line<'a>() -> Element<'a, Message> {
    container(Space::new())
        .width(1)
        .height(Length::Fill)
        .style(theme::separator)
        .into()
}

pub fn muted<'a>(content: impl text::IntoFragment<'a>) -> iced::widget::Text<'a> {
    text(content).size(theme::TEXT_SMALL).style(theme::muted)
}

pub fn heading<'a>(content: impl text::IntoFragment<'a>) -> iced::widget::Text<'a> {
    text(content).font(SEMIBOLD)
}

/// A standard push button; disabled when `on_press` is `None`.
pub fn push<'a>(
    label: impl text::IntoFragment<'a>,
    on_press: Option<Message>,
) -> iced::widget::Button<'a, Message> {
    button(text(label).size(theme::TEXT_SMALL))
        .on_press_maybe(on_press)
        .padding([4, 10])
        .style(theme::push)
}

/// A button of the bottom row of a dialog or wizard, in the given `theme` button style.
pub fn dialog_button<'a>(
    label: impl text::IntoFragment<'a>,
    on_press: Option<Message>,
    style: fn(&iced::Theme, button::Status) -> button::Style,
) -> iced::widget::Button<'a, Message> {
    button(text(label).size(theme::TEXT_SMALL))
        .on_press_maybe(on_press)
        .padding([6, 14])
        .style(style)
}

pub fn link<'a>(label: impl text::IntoFragment<'a>, on_press: Message) -> Element<'a, Message> {
    button(text(label).size(theme::TEXT_SMALL))
        .on_press(on_press)
        .padding(0)
        .style(theme::link)
        .into()
}

/// A link that leaves the app.
pub fn external_link<'a>(label: impl text::IntoFragment<'a>, url: &str) -> Element<'a, Message> {
    button(
        row![
            text(label).size(theme::TEXT_SMALL),
            icon::arrow_up_right(11.0).style(theme::icon_accent)
        ]
        .spacing(3)
        .align_y(Alignment::Center),
    )
    .on_press(Message::OpenLink(url.to_string()))
    .padding(0)
    .style(theme::link)
    .into()
}

/// A checkbox; disabled when `on_toggle` is `None`.
pub fn check<'a>(
    label: &'a str,
    checked: bool,
    on_toggle: Option<impl Fn(bool) -> Message + 'a>,
) -> Element<'a, Message> {
    checkbox(checked)
        .label(label)
        .on_toggle_maybe(on_toggle)
        .size(15)
        .spacing(8)
        .text_size(theme::TEXT)
        .style(theme::check)
        .into()
}

pub fn tip<'a>(content: impl Into<Element<'a, Message>>, label: &'a str) -> Element<'a, Message> {
    tooltip(
        content,
        container(text(label).size(theme::TEXT_SMALL))
            .padding([3, 8])
            .style(theme::tooltip),
        tooltip::Position::Bottom,
    )
    .gap(4)
    .into()
}

/// A page inside the main window: a title bar over scrollable content.
pub fn page<'a>(title: &'a str, content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    column![
        container(heading(title).size(theme::TEXT_TITLE))
            .padding([12, 20])
            .width(Length::Fill),
        horizontal_line(),
        iced::widget::scrollable(container(content).padding(20).width(Length::Fill))
            .style(theme::scroll)
            .height(Length::Fill),
    ]
    .into()
}
