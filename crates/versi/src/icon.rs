use iced::Theme;
use iced::widget::svg;

use crate::theme;

type Icon = svg::Svg<'static, Theme>;

fn icon(bytes: &'static [u8], size: f32) -> Icon {
    svg(svg::Handle::from_memory(bytes))
        .width(size)
        .height(size)
        .style(theme::icon)
}

macro_rules! icons {
    ($($name:ident => $file:literal,)*) => {
        $(pub fn $name(size: f32) -> Icon {
            icon(include_bytes!(concat!("../../../assets/icons/", $file, ".svg")), size)
        })*
    };
}

icons! {
    arrow_up_right => "arrow-up-right",
    check => "check",
    chevron_down => "chevron-down",
    chevron_right => "chevron-right",
    close => "close",
    info => "info",
    layers => "layers",
    more => "ellipsis",
    refresh => "refresh",
    settings => "settings",
}

pub fn warning(size: f32) -> Icon {
    icon(include_bytes!("../../../assets/icons/warning.svg"), size).style(theme::icon_warning)
}
