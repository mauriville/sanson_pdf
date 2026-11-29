use super::*;

pub(super) fn thumbnail_row(
    workspace: &mut Workspace,
    page: usize,
    request_thumbnail: bool,
    cx: &mut Context<Workspace>,
) -> gpui_kit::AnyElement {
    if request_thumbnail {
        workspace.request_thumbnail(page as u32, cx);
    }
    let selected = workspace.selected_pages.contains(&(page as u32));
    let drag_pages = if selected {
        workspace.selected_page_indices()
    } else {
        vec![page as u32]
    };
    workspace.next_image_use = workspace.next_image_use.wrapping_add(1);
    let image = workspace
        .thumbnail_images
        .get_mut(&(page as u32))
        .map(|cached| {
            cached.last_used = workspace.next_image_use;
            cached.image.clone()
        });
    let page_size = workspace
        .document
        .as_ref()
        .and_then(|document| document.page_sizes.get(page));
    let (image_width, image_height) = page_size
        .map(|size| fitted_thumbnail_size(size.width_pt, size.height_pt))
        .unwrap_or((104.0, 136.0));
    let image_view = div()
        .w(px(image_width))
        .h(px(image_height))
        .bg(gpui_kit::rgb(0xffffff))
        .shadow_sm();
    let image_view = if let Some(image) = image {
        image_view.child(img(image).size_full())
    } else {
        image_view.flex().items_center().justify_center().child(
            div()
                .text_xs()
                .text_color(theme::secondary_text())
                .child("…"),
        )
    };
    let button = Button::new(format!("thumbnail-{page}"))
        .ghost()
        .w_full()
        .h(px(THUMBNAIL_ROW_HEIGHT))
        .on_click(cx.listener(move |workspace, event, _, cx| {
            workspace.select_page(page as u32, event, cx);
        }))
        .child(
            v_flex()
                .w_full()
                .items_center()
                .justify_center()
                .gap_2()
                .p_1()
                .rounded(px(8.0))
                .border_1()
                .border_color(if selected {
                    theme::accent()
                } else {
                    gpui_kit::hsla(0.0, 0.0, 0.0, 0.0)
                })
                .bg(if selected {
                    theme::selection()
                } else {
                    gpui_kit::hsla(0.0, 0.0, 0.0, 0.0)
                })
                .child(image_view)
                .child(
                    div()
                        .text_xs()
                        .text_color(if selected {
                            theme::primary_text()
                        } else {
                            theme::secondary_text()
                        })
                        .child(format!("Page {}", page + 1)),
                ),
        );
    div()
        .id(format!("draggable-thumbnail-{page}"))
        .w_full()
        .h(px(THUMBNAIL_ROW_HEIGHT))
        .child(button)
        .on_drag(drag_pages, |pages, _, _, cx| {
            cx.new(|_| DragPreview {
                label: if pages.len() == 1 {
                    format!("Move page {}", pages[0] + 1)
                } else {
                    format!("Move {} pages", pages.len())
                },
            })
        })
        .on_drop::<Vec<u32>>(cx.listener(move |workspace, pages: &Vec<u32>, window, cx| {
            workspace.reorder_drop(pages, page as u32, window.window_handle(), cx);
        }))
        .drag_over::<Vec<u32>>(|style, _, _, _| {
            style.border_2().border_color(theme::glass_border())
        })
        .into_any_element()
}

pub(super) fn render(workspace: &mut Workspace, cx: &mut Context<Workspace>) -> Div {
    let mut sidebar = v_flex()
        .w(px(theme::SIDEBAR_WIDTH))
        .h_full()
        .min_h_0()
        .gap_2()
        .p_3()
        .bg(theme::sidebar_tint())
        .child(Label::new("Recent").text_color(theme::primary_text()));

    if workspace.recent_files.is_empty() {
        sidebar = sidebar.child(
            div()
                .pb_2()
                .text_xs()
                .text_color(theme::secondary_text())
                .child("Recently opened PDFs will appear here."),
        );
    } else {
        for path in workspace.recent_files.iter().take(4) {
            let path = path.clone();
            let label = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());
            sidebar = sidebar.child(
                ui::secondary_button(
                    format!(
                        "recent-{}",
                        workspace
                            .recent_files
                            .iter()
                            .position(|recent| recent == &path)
                            .unwrap_or(0)
                    ),
                    label,
                )
                .w_full()
                .on_click(cx.listener(move |workspace, _, _, cx| {
                    workspace.load_path(path.clone(), cx);
                })),
            );
        }
    }

    sidebar = sidebar.child(Label::new("Pages").text_color(theme::primary_text()));
    let Some(document) = workspace.document.as_ref() else {
        return sidebar;
    };
    if document.page_count == 0 {
        return sidebar;
    }
    let count = document.page_count as usize;
    let row_sizes = Rc::new(
        (0..count)
            .map(|_| size(px(theme::SIDEBAR_WIDTH - 24.0), px(THUMBNAIL_ROW_HEIGHT)))
            .collect(),
    );
    let measure_page = if workspace.thumbnail_scroll.top_item() == 0 {
        count - 1
    } else {
        0
    };
    let list = v_virtual_list(
        cx.entity(),
        "page-thumbnails",
        row_sizes,
        move |workspace, range, _, cx| {
            let is_measurement_pass =
                count > 1 && range.start == measure_page && range.end == measure_page + 1;
            if !is_measurement_pass {
                workspace.visible_thumbnails = range.clone();
                workspace.cancel_offscreen_thumbnail_requests();
            }
            range
                .map(|page| thumbnail_row(workspace, page, !is_measurement_pass, cx))
                .collect()
        },
    )
    .with_item_to_measure_index(measure_page)
    .track_scroll(&workspace.thumbnail_scroll)
    .size_full();
    sidebar.child(div().flex_1().min_h_0().child(list))
}
