use std::sync::Arc;

use gpui_kit::RenderImage;
use gpui_kit::{
    Bounds, Corners, Div, IntoElement, ParentElement as _, Styled as _, Window, canvas, div, point,
    px, size,
};

use crate::theme;

pub struct BackdropPage {
    pub origin: (f32, f32),
    pub size: (f32, f32),
    pub image: Arc<RenderImage>,
}

/// A glass surface that samples the already-blurred page images beneath it.
pub fn frosted_panel(
    content: impl IntoElement,
    radius: f32,
    backdrop_pages: Vec<BackdropPage>,
) -> Div {
    let backdrop = canvas(
        |_, _, _| (),
        move |panel_bounds, _, window: &mut Window, _| {
            if theme::reduce_transparency() {
                return;
            }
            let rounded = Corners::all(px(radius));
            for page in backdrop_pages {
                let image_bounds = Bounds::new(
                    point(px(page.origin.0), px(page.origin.1)),
                    size(px(page.size.0), px(page.size.1)),
                );
                if panel_bounds.intersects(&image_bounds) {
                    let _ = window.paint_image(
                        panel_bounds,
                        image_bounds,
                        rounded,
                        page.image,
                        0,
                        false,
                    );
                }
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .right_0()
    .bottom_0();

    div()
        .relative()
        .rounded(px(radius))
        .overflow_hidden()
        .shadow_lg()
        .child(backdrop)
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .bottom_0()
                .rounded(px(radius))
                .border_1()
                .border_color(theme::glass_border())
                .bg(theme::glass_tint()),
        )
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
