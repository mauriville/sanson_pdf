use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::{Hsla, hsla, rgb};

pub const SIDEBAR_WIDTH: f32 = 232.0;
pub const PAGE_GUTTER: f32 = 28.0;
pub const CONTROL_HEIGHT: f32 = 32.0;
pub const BUTTON_RADIUS: f32 = 8.0;
pub const PANEL_RADIUS: f32 = 16.0;
pub const PILL_RADIUS: f32 = 24.0;

static DARK_MODE: AtomicBool = AtomicBool::new(true);
static REDUCE_TRANSPARENCY: AtomicBool = AtomicBool::new(false);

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
    pub accent_text: Hsla,
    pub selection: Hsla,
}

impl Palette {
    pub fn light() -> Self {
        Self {
            canvas: rgb(0xe9edf3).into(),
            sidebar: hsla(215.0, 0.28, 0.98, 0.94),
            chrome: hsla(215.0, 0.24, 0.99, 0.96),
            glass: hsla(210.0, 0.34, 0.99, 0.66),
            glass_border: hsla(215.0, 0.24, 0.55, 0.32),
            glass_highlight: hsla(0.0, 0.0, 1.0, 0.88),
            primary_text: rgb(0x202b3a).into(),
            secondary_text: rgb(0x5b6879).into(),
            accent: rgb(0x3478e5).into(),
            accent_text: rgb(0xffffff).into(),
            selection: hsla(214.0, 0.78, 0.52, 0.18),
        }
    }

    pub fn dark() -> Self {
        Self {
            canvas: rgb(0x171c25).into(),
            sidebar: hsla(220.0, 0.22, 0.15, 0.97),
            chrome: hsla(220.0, 0.23, 0.17, 0.98),
            glass: hsla(220.0, 0.24, 0.18, 0.76),
            glass_border: hsla(215.0, 0.22, 0.92, 0.18),
            glass_highlight: hsla(0.0, 0.0, 1.0, 0.28),
            primary_text: rgb(0xf3f6fb).into(),
            secondary_text: rgb(0xaeb8c7).into(),
            accent: rgb(0x74a7ff).into(),
            accent_text: rgb(0x111a28).into(),
            selection: hsla(214.0, 0.85, 0.62, 0.24),
        }
    }

    pub fn current() -> Self {
        if DARK_MODE.load(Ordering::Relaxed) {
            Self::dark()
        } else {
            Self::light()
        }
    }
}

pub fn set_appearance(dark: bool, reduce_transparency: bool) {
    DARK_MODE.store(dark, Ordering::Relaxed);
    REDUCE_TRANSPARENCY.store(reduce_transparency, Ordering::Relaxed);
}

pub fn reduce_transparency() -> bool {
    REDUCE_TRANSPARENCY.load(Ordering::Relaxed)
}

pub fn canvas() -> Hsla {
    Palette::current().canvas
}

pub fn sidebar_tint() -> Hsla {
    if reduce_transparency() {
        if DARK_MODE.load(Ordering::Relaxed) {
            rgb(0x202631).into()
        } else {
            rgb(0xf8faff).into()
        }
    } else {
        Palette::current().sidebar
    }
}

pub fn chrome_tint() -> Hsla {
    if reduce_transparency() {
        if DARK_MODE.load(Ordering::Relaxed) {
            rgb(0x202631).into()
        } else {
            rgb(0xf8faff).into()
        }
    } else {
        Palette::current().chrome
    }
}

pub fn glass_tint() -> Hsla {
    let palette = Palette::current();
    if reduce_transparency() {
        if DARK_MODE.load(Ordering::Relaxed) {
            hsla(220.0, 0.22, 0.16, 1.0)
        } else {
            rgb(0xf8faff).into()
        }
    } else {
        palette.glass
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
