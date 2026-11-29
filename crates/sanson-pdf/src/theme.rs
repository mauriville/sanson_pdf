use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use gpui_kit::{Hsla, hsla, rgb};
use serde::{Deserialize, Serialize};

pub const SIDEBAR_WIDTH: f32 = 232.0;
pub const PAGE_GUTTER: f32 = 28.0;
pub const CONTROL_HEIGHT: f32 = 32.0;
pub const BUTTON_RADIUS: f32 = 8.0;
pub const PANEL_RADIUS: f32 = 16.0;
pub const PILL_RADIUS: f32 = 24.0;

static DARK_MODE: AtomicBool = AtomicBool::new(true);
static REDUCE_TRANSPARENCY: AtomicBool = AtomicBool::new(false);
static COLOR_THEME: AtomicU8 = AtomicU8::new(ColorTheme::Green as u8);

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[repr(u8)]
#[serde(rename_all = "snake_case")]
pub enum ColorTheme {
    Red,
    #[default]
    Green,
    Blue,
    Brown,
    Gray,
    Pink,
}

impl ColorTheme {
    pub const ALL: [Self; 6] = [
        Self::Red,
        Self::Green,
        Self::Blue,
        Self::Brown,
        Self::Gray,
        Self::Pink,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Red => "Red",
            Self::Green => "Green",
            Self::Blue => "Blue",
            Self::Brown => "Brown",
            Self::Gray => "Gray",
            Self::Pink => "Pink",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Red => "red",
            Self::Green => "green",
            Self::Blue => "blue",
            Self::Brown => "brown",
            Self::Gray => "gray",
            Self::Pink => "pink",
        }
    }

    fn from_value(value: u8) -> Self {
        match value {
            0 => Self::Red,
            1 => Self::Green,
            2 => Self::Blue,
            3 => Self::Brown,
            4 => Self::Gray,
            5 => Self::Pink,
            _ => Self::Green,
        }
    }

    fn hue_saturation(self) -> (f32, f32, f32, f32) {
        match self {
            Self::Red => (5.0, 0.72, 0.39, 0.70),
            Self::Green => (145.0, 0.68, 0.30, 0.70),
            Self::Blue => (214.0, 0.78, 0.48, 0.72),
            Self::Brown => (26.0, 0.55, 0.35, 0.70),
            Self::Gray => (220.0, 0.07, 0.37, 0.72),
            Self::Pink => (333.0, 0.64, 0.38, 0.72),
        }
    }

    fn surface_saturation(self) -> f32 {
        match self {
            Self::Red => 0.10,
            Self::Green => 0.12,
            Self::Blue => 0.20,
            Self::Brown => 0.13,
            Self::Gray => 0.025,
            Self::Pink => 0.11,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub canvas: Hsla,
    pub sidebar: Hsla,
    pub chrome: Hsla,
    pub glass: Hsla,
    pub glass_border: Hsla,
    pub glass_highlight: Hsla,
    pub primary_text: Hsla,
    pub secondary_text: Hsla,
    pub accent: Hsla,
    pub accent_hover: Hsla,
    pub accent_active: Hsla,
    pub accent_text: Hsla,
    pub selection: Hsla,
}

impl Palette {
    pub fn for_theme(color_theme: ColorTheme, dark: bool) -> Self {
        let (hue_degrees, saturation, light_accent, dark_accent) = color_theme.hue_saturation();
        let hue = hue_degrees / 360.0;
        let surface_saturation = color_theme.surface_saturation();
        let accent_saturation = if dark { saturation * 0.78 } else { saturation };
        let accent_lightness = if dark { dark_accent } else { light_accent };
        let accent = hsla(hue, accent_saturation, accent_lightness, 1.0);
        let surface_lightness = if dark { 0.12 } else { 0.94 };
        let sidebar_lightness = if dark { 0.15 } else { 0.98 };
        let chrome_lightness = if dark { 0.17 } else { 0.99 };
        let glass_lightness = if dark { 0.18 } else { 0.99 };
        let surface_saturation = if dark {
            surface_saturation * 0.82
        } else {
            surface_saturation
        };
        let accent_foreground = if dark {
            rgb(0x111a28).into()
        } else {
            rgb(0xffffff).into()
        };
        let (primary_text, secondary_text) = if dark {
            (rgb(0xf3f6fb).into(), rgb(0xaeb8c7).into())
        } else {
            (rgb(0x202b3a).into(), rgb(0x5b6879).into())
        };

        Self {
            canvas: hsla(hue, surface_saturation, surface_lightness, 1.0),
            sidebar: hsla(hue, surface_saturation, sidebar_lightness, 0.94),
            chrome: hsla(hue, surface_saturation, chrome_lightness, 0.96),
            glass: hsla(
                hue,
                surface_saturation,
                glass_lightness,
                if dark { 0.76 } else { 0.66 },
            ),
            glass_border: hsla(
                hue,
                saturation * 0.32,
                if dark { 0.92 } else { 0.55 },
                if dark { 0.18 } else { 0.32 },
            ),
            glass_highlight: hsla(0.0, 0.0, 1.0, if dark { 0.28 } else { 0.88 }),
            primary_text,
            secondary_text,
            accent,
            accent_hover: hsla(
                hue,
                accent_saturation,
                (accent_lightness + if dark { 0.06 } else { -0.05 }).clamp(0.0, 1.0),
                1.0,
            ),
            accent_active: hsla(
                hue,
                accent_saturation,
                (accent_lightness + if dark { -0.07 } else { -0.09 }).clamp(0.0, 1.0),
                1.0,
            ),
            accent_text: accent_foreground,
            selection: hsla(
                hue,
                accent_saturation,
                if dark { 0.60 } else { 0.48 },
                if dark { 0.24 } else { 0.18 },
            ),
        }
    }

    pub fn current() -> Self {
        let color_theme = ColorTheme::from_value(COLOR_THEME.load(Ordering::Relaxed));
        Self::for_theme(color_theme, DARK_MODE.load(Ordering::Relaxed))
    }
}

pub fn set_appearance(dark: bool, reduce_transparency: bool, color_theme: ColorTheme) {
    DARK_MODE.store(dark, Ordering::Relaxed);
    REDUCE_TRANSPARENCY.store(reduce_transparency, Ordering::Relaxed);
    COLOR_THEME.store(color_theme as u8, Ordering::Relaxed);
}

pub fn color_theme_swatch(color_theme: ColorTheme) -> Hsla {
    Palette::for_theme(color_theme, DARK_MODE.load(Ordering::Relaxed)).accent
}

pub fn reduce_transparency() -> bool {
    REDUCE_TRANSPARENCY.load(Ordering::Relaxed)
}

fn opaque(color: Hsla) -> Hsla {
    hsla(color.h, color.s, color.l, 1.0)
}

pub fn canvas() -> Hsla {
    Palette::current().canvas
}

pub fn sidebar_tint() -> Hsla {
    let color = Palette::current().sidebar;
    if reduce_transparency() {
        opaque(color)
    } else {
        color
    }
}

pub fn chrome_tint() -> Hsla {
    let color = Palette::current().chrome;
    if reduce_transparency() {
        opaque(color)
    } else {
        color
    }
}

pub fn glass_tint() -> Hsla {
    let color = Palette::current().glass;
    if reduce_transparency() {
        opaque(color)
    } else {
        color
    }
}

pub fn glass_highlight() -> Hsla {
    Palette::current().glass_highlight
}

pub fn glass_border() -> Hsla {
    Palette::current().glass_border
}

pub fn primary_text() -> Hsla {
    Palette::current().primary_text
}

pub fn secondary_text() -> Hsla {
    Palette::current().secondary_text
}

pub fn accent() -> Hsla {
    Palette::current().accent
}

pub fn accent_text() -> Hsla {
    Palette::current().accent_text
}

pub fn selection() -> Hsla {
    Palette::current().selection
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(color: Hsla) -> f32 {
        let rgb = color.to_rgb();
        let linear = |channel: f32| {
            if channel <= 0.04045 {
                channel / 12.92
            } else {
                ((channel + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(rgb.r) + 0.7152 * linear(rgb.g) + 0.0722 * linear(rgb.b)
    }

    fn contrast(first: Hsla, second: Hsla) -> f32 {
        let (lighter, darker) = {
            let first = luminance(first);
            let second = luminance(second);
            if first >= second {
                (first, second)
            } else {
                (second, first)
            }
        };
        (lighter + 0.05) / (darker + 0.05)
    }

    #[test]
    fn every_color_theme_has_readable_light_and_dark_palettes() {
        for color_theme in ColorTheme::ALL {
            for dark in [false, true] {
                let palette = Palette::for_theme(color_theme, dark);
                let (hue_degrees, _, _, _) = color_theme.hue_saturation();
                assert!(
                    (palette.accent.h - hue_degrees / 360.0).abs() < f32::EPSILON,
                    "{} hue was not normalized for gpui-kit",
                    color_theme.label()
                );
                assert!(
                    contrast(palette.primary_text, palette.canvas) >= 4.5,
                    "{} {} primary text contrast is too low",
                    color_theme.label(),
                    if dark { "dark" } else { "light" }
                );
                assert!(
                    contrast(palette.secondary_text, palette.canvas) >= 4.5,
                    "{} {} secondary text contrast is too low",
                    color_theme.label(),
                    if dark { "dark" } else { "light" }
                );
                assert!(
                    contrast(palette.accent_text, palette.accent) >= 4.5,
                    "{} {} accent text contrast is too low",
                    color_theme.label(),
                    if dark { "dark" } else { "light" }
                );
            }
        }
    }
}
