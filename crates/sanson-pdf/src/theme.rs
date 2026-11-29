use gpui_kit::{Hsla, hsla, rgb};

pub const SIDEBAR_WIDTH: f32 = 232.0;
pub const PAGE_GUTTER: f32 = 28.0;
pub const GLASS_PANEL_WIDTH: f32 = 108.0;
pub const GLASS_PANEL_HEIGHT: f32 = 42.0;
pub const GLASS_PANEL_RADIUS: f32 = 21.0;

pub fn canvas() -> Hsla {
    rgb(0x1f242d).into()
}

pub fn sidebar_tint() -> Hsla {
    hsla(220.0, 0.18, 0.13, 0.82)
}

pub fn chrome_tint() -> Hsla {
    hsla(220.0, 0.18, 0.16, 0.78)
}

pub fn glass_tint() -> Hsla {
    hsla(210.0, 0.25, 0.98, 0.58)
}

pub fn glass_highlight() -> Hsla {
    hsla(0.0, 0.0, 1.0, 0.82)
}

pub fn glass_border() -> Hsla {
    hsla(0.0, 0.0, 1.0, 0.72)
}

pub fn glass_text() -> Hsla {
    rgb(0x17202b).into()
}

pub fn primary_text() -> Hsla {
    rgb(0xf4f6fa).into()
}

pub fn secondary_text() -> Hsla {
    rgb(0xb0bac8).into()
}
