use super::*;

pub(super) fn render(
    workspace: &mut Workspace,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> gpui_kit::AnyElement {
    let Some(document) = workspace.document.as_ref() else {
        let message = workspace.pdfium_error.as_ref().map_or_else(
            || workspace.status.clone(),
            |error| {
                format!(
                    "PDFium was not found. Run scripts/get-pdfium for this platform.\n\n{error}"
                )
            },
        );
        return div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p_8()
            .text_color(theme::secondary_text())
            .child(message)
            .into_any_element();
    };
    let page_sizes: Vec<_> = document
        .page_sizes
        .iter()
        .map(|page| (page.width_pt, page.height_pt))
        .collect();
    let zoom = workspace.zoom;
    let scale_factor = window.scale_factor();
    let display_sizes: Vec<_> = page_sizes
        .iter()
        .map(|(width, height)| (*width * zoom, *height * zoom))
        .collect();
    let viewport_width = (window.bounds().size.width.as_f32() - theme::SIDEBAR_WIDTH).max(240.0);
    let max_page_width = display_sizes
        .iter()
        .map(|(width, _)| *width + PAGE_GAP * 2.0)
        .fold(0.0_f32, f32::max);
    let content_width = viewport_width.max(max_page_width);
    let item_sizes = Rc::new(
        display_sizes
            .iter()
            .map(|(_, height)| size(px(content_width), px(*height + PAGE_GAP * 2.0)))
            .collect(),
    );
    let view = cx.entity();
    let measure_page = if workspace.page_scroll.top_item() == 0 {
        page_sizes.len().saturating_sub(1)
    } else {
        0
    };
    let list = v_virtual_list(
        view,
        "pdf-pages",
        item_sizes,
        move |workspace, range, window, cx| {
            let is_measurement_pass = page_sizes.len() > 1
                && range.start == measure_page
                && range.end == measure_page + 1;
            if !is_measurement_pass {
                workspace.visible_pages = range.clone();
                workspace.cancel_offscreen_page_requests(&range);
                workspace.cancel_offscreen_thumbnail_requests();

                let render_range = range.start.saturating_sub(1)
                    ..range.end.saturating_add(1).min(display_sizes.len());
                for page in render_range {
                    let (width_pt, height_pt) = page_sizes[page];
                    let scale = bounded_render_scale(width_pt, height_pt, zoom, scale_factor);
                    let scale_bucket = (scale * 100.0).round().max(1.0) as u32;
                    workspace.request_page_render(page as u32, scale_bucket, cx);
                    if !workspace.thumbnail_images.contains_key(&(page as u32)) {
                        workspace.request_thumbnail(page as u32, cx);
                    }
                }
            }
            range
                .map(|page| {
                    let (width, height) = display_sizes[page];
                    let (width_pt, height_pt) = page_sizes[page];
                    let scale = bounded_render_scale(width_pt, height_pt, zoom, scale_factor);
                    let scale_bucket = (scale * 100.0).round().max(1.0) as u32;
                    workspace.page_row(
                        PageRowLayout {
                            page,
                            row_width: content_width,
                            width,
                            height,
                            scale_bucket,
                            zoom,
                        },
                        window,
                        cx,
                    )
                })
                .collect()
        },
    )
    .with_item_to_measure_index(measure_page)
    .track_scroll(&workspace.page_scroll)
    .size_full();
    div()
        .id("viewer-scroll")
        .flex_1()
        .min_w_0()
        .h_full()
        .overflow_x_scroll()
        .bg(theme::canvas())
        .child(div().w(px(content_width)).h_full().child(list))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|workspace, _, window, cx| {
                window.focus(&workspace.focus_handle, cx);
            }),
        )
        .into_any_element()
}
