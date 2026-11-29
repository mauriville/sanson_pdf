use std::sync::Arc;

use gpui_kit::base::StyledExt as _;
use gpui_kit::{
    InteractiveElement as _, IntoElement, ParentElement as _, RenderImage, Styled as _, div, img,
    px,
};

use crate::theme;

pub fn zoom_pill(backdrop: Option<Arc<RenderImage>>) -> impl IntoElement {
    let mut panel = div()
        .id("glass-zoom-pill")
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .w(px(theme::GLASS_PANEL_WIDTH))
        .h(px(theme::GLASS_PANEL_HEIGHT))
        .rounded(px(theme::GLASS_PANEL_RADIUS))
        .overflow_hidden()
        .border_1()
        .border_color(theme::glass_border());

    if let Some(backdrop) = backdrop {
        panel = panel.child(
            img(backdrop)
                .absolute()
                .top_0()
                .right_0()
                .bottom_0()
                .left_0()
                .size_full()
                .rounded(px(theme::GLASS_PANEL_RADIUS)),
        );
    }

    panel
        .child(
            div()
                .absolute()
                .top_0()
                .right_0()
                .bottom_0()
                .left_0()
                .rounded(px(theme::GLASS_PANEL_RADIUS))
                .bg(theme::glass_tint()),
        )
        .child(
            div()
                .absolute()
                .top_0()
                .right(px(12.0))
                .left(px(12.0))
                .h(px(1.0))
                .bg(theme::glass_highlight()),
        )
        .child(
            div()
                .relative()
                .text_sm()
                .font_medium()
                .text_color(theme::glass_text())
                .child("100%"),
        )
}
