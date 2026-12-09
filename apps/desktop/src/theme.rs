//! Light theme (antinote-inspired). Dark theme can come later.

use crate::fonts;
use gpui::{Background, Hsla, linear_color_stop, linear_gradient, rgb, rgba};

/// Bundled (see `fonts.rs`), so bold/italic weights are always available.
pub const UI_FONT: &str = fonts::INTER.name;
pub const MONO_FONT: &str = "JetBrains Mono";

pub const FONT_SIZE: f32 = 15.0;
pub const LINE_HEIGHT: f32 = 1.55;
pub const PAD_X: f32 = 22.0;
/// The header floats over the text and only shows on hover, so the text
/// starts near the top instead of below it.
pub const PAD_TOP: f32 = 14.0;
pub const PAD_BOTTOM: f32 = 28.0;

pub const WINDOW_W: f32 = 380.0;
pub const WINDOW_H: f32 = 460.0;
pub const HEADER_H: f32 = 34.0;
/// Corner radius of the (client-decorated) window.
pub const WINDOW_RADIUS: f32 = 10.0;
pub const DOT_SPACING: f32 = 18.0;

fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}
fn ca(hex: u32) -> Hsla {
    rgba(hex).into()
}

pub fn bg() -> Hsla {
    c(0xfbfaf7)
}
pub fn dots() -> Hsla {
    c(0xe2ded5)
}
pub fn ink() -> Hsla {
    c(0x26241f)
}
pub fn muted() -> Hsla {
    c(0x8a867c)
}
pub fn marker() -> Hsla {
    c(0xbab5a9)
}
pub fn accent() -> Hsla {
    c(0x3d6fd8)
}
pub fn code_bg() -> Hsla {
    c(0xf0ede6)
}
pub fn selection() -> Hsla {
    ca(0x3d6fd833)
}
pub fn border() -> Hsla {
    c(0xe7e4dc)
}
pub fn scrollbar() -> Hsla {
    ca(0x26241f30)
}
/// Scrollbar thumb under the pointer or being dragged.
pub fn scrollbar_active() -> Hsla {
    ca(0x26241f60)
}
/// Background colour fading to transparent, top to bottom.
pub fn header_bg() -> Background {
    linear_gradient(
        180.,
        linear_color_stop(bg(), 0.),
        linear_color_stop(Hsla { a: 0., ..bg() }, 1.),
    )
}
pub fn ok() -> Hsla {
    c(0x3aa267)
}
pub fn warn() -> Hsla {
    c(0xd08a2c)
}
pub fn error() -> Hsla {
    c(0xc4473a)
}
pub fn hover() -> Hsla {
    ca(0x26241f10)
}
/// Key cap background inside the (dark) tooltip.
pub fn tooltip_key() -> Hsla {
    ca(0xffffff26)
}
/// Explanation text inside the (dark) tooltip.
pub fn tooltip_detail() -> Hsla {
    ca(0xffffffb3)
}

pub fn heading_size(level: u8) -> f32 {
    match level {
        1 => 22.0,
        2 => 19.0,
        3 => 17.0,
        _ => FONT_SIZE,
    }
}
