use gpui_kit::{Div, IntoElement, ParentElement as _, Styled as _, div, px};

use crate::theme;

/// A lightweight translucent surface for floating controls and dialogs.
pub fn panel(content: impl IntoElement, radius: f32) -> Div {
    div()
        .relative()
        .rounded(px(radius))
        .overflow_hidden()
        .border_1()
        .border_color(theme::glass_border())
        .bg(theme::glass_tint())
        .shadow_lg()
        .child(content)
        .child(
            div()
                .absolute()
                .top_0()
                .left(px(12.0))
                .right(px(12.0))
                .h(px(1.0))
                .bg(theme::glass_highlight()),
        )
}
