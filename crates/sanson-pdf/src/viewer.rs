use std::sync::Arc;

use gpui_kit::{
    InteractiveElement as _, IntoElement, ParentElement as _, RenderImage,
    StatefulInteractiveElement as _, Styled as _, div, img, px,
};

use crate::{glass::zoom_pill, theme};

pub fn document_canvas(
    page: Option<Arc<RenderImage>>,
    glass_backdrop: Option<Arc<RenderImage>>,
    page_width: u32,
    page_height: u32,
    status: &str,
) -> impl IntoElement {
    let mut canvas = div()
        .id("document-canvas")
        .relative()
        .flex()
        .flex_1()
        .h_full()
        .items_start()
        .justify_start()
        .p(px(theme::PAGE_GUTTER))
        .overflow_y_scroll()
        .overflow_x_scroll()
        .bg(theme::canvas());

    if let Some(page) = page {
        let page_view = div()
            .id("pdf-page-0")
            .relative()
            .flex_shrink_0()
            .w(px(page_width as f32))
            .h(px(page_height as f32))
            .shadow_lg()
            .child(img(page).size_full())
            .child(
                div()
                    .absolute()
                    .top(px(theme::PAGE_GUTTER))
                    .right(px(theme::PAGE_GUTTER))
                    .child(zoom_pill(glass_backdrop)),
            );
        canvas = canvas.child(page_view);
    } else {
        canvas = canvas.child(
            div()
                .text_color(theme::secondary_text())
                .text_sm()
                .child(status.to_owned()),
        );
    }

    canvas
}
