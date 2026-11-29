//! Colours and widget styles: one flat, dense desktop look in a light and a dark variant.

use iced::overlay::menu;
use iced::theme::Palette;
use iced::widget::{
    button, checkbox, container, pick_list, progress_bar, scrollable, svg, text, text_input,
};
use iced::{Background, Border, Color, Shadow, Theme, Vector, color};

pub const RADIUS: f32 = 5.0;
pub const TEXT: f32 = 13.0;
pub const TEXT_SMALL: f32 = 12.0;
pub const TEXT_TINY: f32 = 11.0;
pub const TEXT_TITLE: f32 = 15.0;

pub const SIDEBAR_WIDTH: f32 = 176.0;
pub const DIALOG_WIDTH: f32 = 460.0;
pub const MENU_WIDTH: f32 = 220.0;

pub fn light() -> Theme {
    Theme::custom(
        "Versi Light".to_string(),
        Palette {
            background: color!(0xff_ffff),
            text: color!(0x1f_1f21),
            primary: color!(0x2f_6f_ed),
            success: color!(0x1e_8e_3e),
            danger: color!(0xd9_30_25),
            warning: color!(0xb0_60_00),
        },
    )
}

pub fn dark() -> Theme {
    Theme::custom(
        "Versi Dark".to_string(),
        Palette {
            background: color!(0x1c_1c1e),
            text: color!(0xec_ecee),
            primary: color!(0x4c_8d_ff),
            success: color!(0x4c_c2_6b),
            danger: color!(0xff_6b_5e),
            warning: color!(0xf0_a0_30),
        },
    )
}

/// Everything the styles below need that the six-colour iced palette does not carry.
struct Colors {
    is_dark: bool,
    palette: Palette,
    /// Sidebar, toolbar and status bar.
    chrome: Color,
    border: Color,
    muted: Color,
    control: Color,
    control_hover: Color,
    control_border: Color,
    hover: Color,
    selected: Color,
}

fn colors(theme: &Theme) -> Colors {
    let palette = theme.palette();
    if theme.extended_palette().is_dark {
        Colors {
            is_dark: true,
            palette,
            chrome: color!(0x25_2527),
            border: color!(0x3a_3a3d),
            muted: color!(0x9a_9aa0),
            control: color!(0x34_3437),
            control_hover: color!(0x3e_3e42),
            control_border: color!(0x4a_4a4e),
            hover: Color::from_rgba(1.0, 1.0, 1.0, 0.05),
            selected: palette.primary.scale_alpha(0.28),
        }
    } else {
        Colors {
            is_dark: false,
            palette,
            chrome: color!(0xf3_f3f5),
            border: color!(0xdc_dce0),
            muted: color!(0x6b_6b72),
            control: color!(0xff_ffff),
            control_hover: color!(0xf4_f4f6),
            control_border: color!(0xc8_c8cd),
            hover: Color::from_rgba(0.0, 0.0, 0.0, 0.04),
            selected: palette.primary.scale_alpha(0.14),
        }
    }
}

fn border(color: Color) -> Border {
    Border {
        color,
        width: 1.0,
        radius: RADIUS.into(),
    }
}

fn popup_shadow() -> Shadow {
    Shadow {
        color: Color::from_rgba(0.0, 0.0, 0.0, 0.3),
        offset: Vector::new(0.0, 4.0),
        blur_radius: 16.0,
    }
}

// Text

pub fn muted(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(colors(theme).muted),
    }
}

pub fn danger_text(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(theme.palette().danger),
    }
}

pub fn warning_text(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(theme.palette().warning),
    }
}

pub fn success_text(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(theme.palette().success),
    }
}

pub fn accent_text(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(theme.palette().primary),
    }
}

// Icons

pub fn icon(theme: &Theme, _status: svg::Status) -> svg::Style {
    svg::Style {
        color: Some(theme.palette().text.scale_alpha(0.7)),
    }
}

pub fn icon_warning(theme: &Theme, _status: svg::Status) -> svg::Style {
    svg::Style {
        color: Some(theme.palette().warning),
    }
}

pub fn icon_accent(theme: &Theme, _status: svg::Status) -> svg::Style {
    svg::Style {
        color: Some(theme.palette().primary),
    }
}

pub fn icon_success(theme: &Theme, _status: svg::Status) -> svg::Style {
    svg::Style {
        color: Some(theme.palette().success),
    }
}

// Containers

fn flat(background: Color) -> container::Style {
    container::Style {
        background: Some(Background::Color(background)),
        ..container::Style::default()
    }
}

/// Sidebar, toolbar, table header and status bar background.
pub fn chrome(theme: &Theme) -> container::Style {
    flat(colors(theme).chrome)
}

/// 1px separator line; give the container a fixed width or height of 1.
pub fn separator(theme: &Theme) -> container::Style {
    flat(colors(theme).border)
}

pub fn dialog(theme: &Theme) -> container::Style {
    let c = colors(theme);
    container::Style {
        background: Some(Background::Color(if c.is_dark {
            c.chrome
        } else {
            c.palette.background
        })),
        border: Border {
            radius: 8.0.into(),
            ..border(c.border)
        },
        shadow: popup_shadow(),
        ..container::Style::default()
    }
}

pub fn backdrop(_theme: &Theme) -> container::Style {
    flat(Color::from_rgba(0.0, 0.0, 0.0, 0.35))
}

pub fn popup(theme: &Theme) -> container::Style {
    let c = colors(theme);
    container::Style {
        background: Some(Background::Color(c.control)),
        border: border(c.control_border),
        shadow: popup_shadow(),
        ..container::Style::default()
    }
}

pub fn tooltip(theme: &Theme) -> container::Style {
    let c = colors(theme);
    container::Style {
        background: Some(Background::Color(c.control)),
        border: border(c.control_border),
        text_color: Some(c.palette.text),
        ..container::Style::default()
    }
}

fn notice(theme: &Theme, tint: Color) -> container::Style {
    container::Style {
        background: Some(Background::Color(tint.scale_alpha(0.12))),
        text_color: Some(theme.palette().text),
        ..container::Style::default()
    }
}

/// Full-width strip for recoverable problems (stale data, failed refresh).
pub fn notice_warning(theme: &Theme) -> container::Style {
    notice(theme, theme.palette().warning)
}

/// Full-width strip for failed operations.
pub fn notice_danger(theme: &Theme) -> container::Style {
    notice(theme, theme.palette().danger)
}

/// Inset area for lists inside dialogs.
pub fn well(theme: &Theme) -> container::Style {
    let c = colors(theme);
    container::Style {
        background: Some(Background::Color(c.hover)),
        border: border(c.border),
        ..container::Style::default()
    }
}

pub fn key_cap(theme: &Theme) -> container::Style {
    let c = colors(theme);
    container::Style {
        background: Some(Background::Color(c.control)),
        border: border(c.control_border),
        ..container::Style::default()
    }
}

// Buttons

fn button_style(background: Option<Color>, text_color: Color, border: Border) -> button::Style {
    button::Style {
        background: background.map(Background::Color),
        text_color,
        border,
        shadow: Shadow::default(),
        snap: true,
    }
}

/// The standard push button.
pub fn push(theme: &Theme, status: button::Status) -> button::Style {
    push_with_text(theme, status, theme.palette().text)
}

fn push_with_text(theme: &Theme, status: button::Status, text_color: Color) -> button::Style {
    let c = colors(theme);
    match status {
        button::Status::Active => {
            button_style(Some(c.control), text_color, border(c.control_border))
        }
        button::Status::Hovered => {
            button_style(Some(c.control_hover), text_color, border(c.control_border))
        }
        button::Status::Pressed => {
            button_style(Some(c.hover), text_color, border(c.control_border))
        }
        button::Status::Disabled => button_style(
            Some(c.control.scale_alpha(0.5)),
            c.muted.scale_alpha(0.7),
            border(c.control_border.scale_alpha(0.5)),
        ),
    }
}

fn filled(status: button::Status, fill: Color) -> button::Style {
    let fill = match status {
        button::Status::Active => fill,
        button::Status::Hovered => fill.scale_alpha(0.88),
        button::Status::Pressed => fill.scale_alpha(0.76),
        button::Status::Disabled => fill.scale_alpha(0.4),
    };
    button_style(Some(fill), Color::WHITE, border(Color::TRANSPARENT))
}

/// The default action of a dialog or page.
pub fn primary(theme: &Theme, status: button::Status) -> button::Style {
    filled(status, theme.palette().primary)
}

/// The confirming action of a destructive dialog.
pub fn destructive(theme: &Theme, status: button::Status) -> button::Style {
    filled(status, theme.palette().danger)
}

fn borderless(
    theme: &Theme,
    status: button::Status,
    active: bool,
    text_color: Color,
) -> button::Style {
    let c = colors(theme);
    let background = match status {
        _ if active => Some(c.selected),
        button::Status::Hovered | button::Status::Pressed => Some(c.hover),
        button::Status::Active | button::Status::Disabled => None,
    };
    let text_color = if status == button::Status::Disabled {
        c.muted.scale_alpha(0.6)
    } else {
        text_color
    };
    button_style(background, text_color, border(Color::TRANSPARENT))
}

/// Toolbar and inline icon buttons: no chrome until hovered.
pub fn flat_button(theme: &Theme, status: button::Status) -> button::Style {
    borderless(theme, status, false, theme.palette().text)
}

pub fn link(theme: &Theme, status: button::Status) -> button::Style {
    let color = theme.palette().primary;
    let color = if status == button::Status::Hovered {
        color.scale_alpha(0.75)
    } else {
        color
    };
    button_style(None, color, Border::default())
}

/// Sidebar entries and list rows: highlighted while selected.
pub fn selectable(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| borderless(theme, status, selected, theme.palette().text)
}

/// A large choice in a list of alternatives, outlined in the accent colour when chosen.
pub fn option(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let mut style = push(theme, status);
        if selected {
            style.border.color = theme.palette().primary;
        }
        style
    }
}

pub fn menu_item(theme: &Theme, status: button::Status) -> button::Style {
    menu_item_with_text(theme, status, theme.palette().text)
}

pub fn menu_item_danger(theme: &Theme, status: button::Status) -> button::Style {
    menu_item_with_text(theme, status, theme.palette().danger)
}

fn menu_item_with_text(theme: &Theme, status: button::Status, text_color: Color) -> button::Style {
    let palette = theme.palette();
    match status {
        button::Status::Hovered | button::Status::Pressed => button_style(
            Some(palette.primary),
            Color::WHITE,
            Border {
                radius: 3.0.into(),
                ..Border::default()
            },
        ),
        button::Status::Active | button::Status::Disabled => {
            borderless(theme, status, false, text_color)
        }
    }
}

// Inputs

pub fn input(theme: &Theme, status: text_input::Status) -> text_input::Style {
    let c = colors(theme);
    let border_color = match status {
        text_input::Status::Focused { .. } => c.palette.primary,
        _ => c.control_border,
    };
    text_input::Style {
        background: Background::Color(c.control),
        border: border(border_color),
        icon: c.muted,
        placeholder: c.muted,
        value: c.palette.text,
        selection: c.palette.primary.scale_alpha(0.35),
    }
}

pub fn dropdown(theme: &Theme, status: pick_list::Status) -> pick_list::Style {
    let c = colors(theme);
    let background = match status {
        pick_list::Status::Active => c.control,
        pick_list::Status::Hovered | pick_list::Status::Opened { .. } => c.control_hover,
    };
    pick_list::Style {
        text_color: c.palette.text,
        placeholder_color: c.muted,
        handle_color: c.muted,
        background: Background::Color(background),
        border: border(c.control_border),
    }
}

pub fn dropdown_menu(theme: &Theme) -> menu::Style {
    let c = colors(theme);
    menu::Style {
        background: Background::Color(c.control),
        border: border(c.control_border),
        text_color: c.palette.text,
        selected_text_color: Color::WHITE,
        selected_background: Background::Color(c.palette.primary),
        shadow: popup_shadow(),
    }
}

pub fn check(theme: &Theme, status: checkbox::Status) -> checkbox::Style {
    let c = colors(theme);
    let (is_checked, disabled) = match status {
        checkbox::Status::Active { is_checked } | checkbox::Status::Hovered { is_checked } => {
            (is_checked, false)
        }
        checkbox::Status::Disabled { is_checked } => (is_checked, true),
    };
    let alpha = if disabled { 0.45 } else { 1.0 };
    checkbox::Style {
        background: Background::Color(if is_checked {
            c.palette.primary.scale_alpha(alpha)
        } else {
            c.control
        }),
        icon_color: Color::WHITE,
        border: Border {
            radius: 3.0.into(),
            ..border(if is_checked {
                Color::TRANSPARENT
            } else {
                c.control_border
            })
        },
        text_color: Some(if disabled { c.muted } else { c.palette.text }),
    }
}

// Misc widgets

pub fn progress(theme: &Theme) -> progress_bar::Style {
    let c = colors(theme);
    progress_bar::Style {
        background: Background::Color(c.border),
        bar: Background::Color(c.palette.primary),
        border: Border {
            radius: 2.0.into(),
            ..Border::default()
        },
    }
}

pub fn scroll(theme: &Theme, status: scrollable::Status) -> scrollable::Style {
    let c = colors(theme);
    let mut style = scrollable::default(theme, status);
    let thumb = |emphasized: bool| scrollable::Rail {
        background: None,
        border: Border::default(),
        scroller: scrollable::Scroller {
            background: Background::Color(c.muted.scale_alpha(if emphasized { 0.7 } else { 0.4 })),
            border: Border {
                radius: 4.0.into(),
                ..Border::default()
            },
        },
    };
    let emphasized = match status {
        scrollable::Status::Active { .. } => false,
        scrollable::Status::Hovered {
            is_vertical_scrollbar_hovered,
            ..
        } => is_vertical_scrollbar_hovered,
        scrollable::Status::Dragged { .. } => true,
    };
    style.vertical_rail = thumb(emphasized);
    style.horizontal_rail = thumb(false);
    style
}
