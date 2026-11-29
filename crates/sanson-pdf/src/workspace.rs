use std::{
    collections::{HashMap, HashSet},
    fs,
    path::PathBuf,
    rc::Rc,
    sync::Arc,
};

use directories::ProjectDirs;
use gpui_kit::{
    AppContext as _, Context, DispatchPhase, Div, FocusHandle, InteractiveElement as _,
    IntoElement, MouseButton, ParentElement as _, Render, RenderImage, ScrollDelta, ScrollStrategy,
    StatefulInteractiveElement as _, Styled as _, Window, canvas,
    component::{
        TitleBar, VirtualListScrollHandle,
        button::{Button, ButtonVariants},
        h_flex,
        input::{Input, InputState},
        label::Label,
        v_flex, v_virtual_list,
    },
    div, img, px, size,
};
use image::{Frame, ImageBuffer, Rgba};
use sanson_core::{Bitmap, DocId, DocMeta, Engine, PdfError, RenderTicket};
use serde::{Deserialize, Serialize};

use crate::theme;

const PAGE_GAP: f32 = 28.0;
const THUMBNAIL_ROW_HEIGHT: f32 = 184.0;
const MAX_HI_RES_PIXELS: f32 = 3_000_000.0;
const MAX_HI_RES_SIDE: f32 = 3_000.0;
const MAX_PAGE_TEXTURES: usize = 8;
const MAX_THUMBNAIL_TEXTURES: usize = 72;
const MAX_RECENT_FILES: usize = 8;
const MIN_ZOOM: f32 = 0.25;
const MAX_ZOOM: f32 = 4.0;

struct CachedImage {
    image: Arc<RenderImage>,
    scale_bucket: u32,
    last_used: u64,
}

#[derive(Serialize, Deserialize, Default)]
struct RecentFiles(Vec<PathBuf>);

pub struct Workspace {
    engine: Option<Engine>,
    current_doc: Option<DocId>,
    document: Option<DocMeta>,
    page_images: HashMap<u32, CachedImage>,
    thumbnail_images: HashMap<u32, CachedImage>,
    pending_pages: HashMap<u32, (u32, RenderTicket)>,
    pending_thumbnails: HashMap<u32, RenderTicket>,
    failed_thumbnails: HashSet<u32>,
    failed_pages: HashMap<(u32, u32), String>,
    retired_images: Vec<Arc<RenderImage>>,
    recent_files: Vec<PathBuf>,
    page_scroll: VirtualListScrollHandle,
    thumbnail_scroll: VirtualListScrollHandle,
    focus_handle: FocusHandle,
    visible_pages: std::ops::Range<usize>,
    visible_thumbnails: std::ops::Range<usize>,
    next_image_use: u64,
    zoom: f32,
    password_path: Option<PathBuf>,
    password_input: gpui_kit::Entity<InputState>,
    status: String,
    pdfium_error: Option<String>,
    open_generation: u64,
}

impl Workspace {
    pub fn new(
        window: &mut Window,
        engine: Option<Engine>,
        pdfium_error: Option<String>,
        initial_path: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) -> Self {
        let password_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("PDF password")
                .masked(true)
        });
        let status = if pdfium_error.is_some() {
            "PDFium is missing. Install it with the script in scripts/.".to_owned()
        } else {
            "Open a PDF to get started.".to_owned()
        };
        let mut workspace = Self {
            engine,
            current_doc: None,
            document: None,
            page_images: HashMap::new(),
            thumbnail_images: HashMap::new(),
            pending_pages: HashMap::new(),
            pending_thumbnails: HashMap::new(),
            failed_thumbnails: HashSet::new(),
            failed_pages: HashMap::new(),
            retired_images: Vec::new(),
            recent_files: read_recent_files(),
            page_scroll: VirtualListScrollHandle::new(),
            thumbnail_scroll: VirtualListScrollHandle::new(),
            focus_handle: cx.focus_handle(),
            visible_pages: 0..0,
            visible_thumbnails: 0..0,
            next_image_use: 0,
            zoom: 1.0,
            password_path: None,
            password_input,
            status,
            pdfium_error,
            open_generation: 0,
        };

        if let Some(path) = initial_path {
            workspace.load_path(path, cx);
        }

        workspace
    }

    fn load_path(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let Some(engine) = self.engine.clone() else {
            return;
        };
        self.open_generation = self.open_generation.wrapping_add(1);
        self.password_path = None;
        let generation = self.open_generation;
        self.status = format!("Opening {}…", path.display());
        cx.notify();
        let view = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            open_pdf_for_view(engine, path, None, generation, view, cx).await;
        })
        .detach();
    }

    fn open_dialog(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.engine.is_none() {
            return;
        }
        let paths = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Open PDF".into()),
        });
        let view = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            if let Ok(Ok(Some(paths))) = paths.await
                && let Some(path) = paths.into_iter().next()
            {
                view.update(cx, |workspace, cx| workspace.load_path(path, cx))
                    .ok();
            }
        })
        .detach();
    }

    fn submit_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.password_path.clone() else {
            return;
        };
        let Some(engine) = self.engine.clone() else {
            return;
        };
        let password = self.password_input.read(cx).unmask_value().to_string();
        self.open_generation = self.open_generation.wrapping_add(1);
        let generation = self.open_generation;
        self.status = "Checking password…".to_owned();
        cx.notify();
        let view = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            open_pdf_for_view(engine, path, Some(password), generation, view, cx).await;
        })
        .detach();
        self.password_input.update(cx, |input, cx| {
            input.set_value("", window, cx);
        });
    }

    fn set_zoom(&mut self, zoom: f32, cx: &mut Context<Self>) {
        let zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        if (zoom - self.zoom).abs() < 0.001 {
            return;
        }
        self.zoom = zoom;
        self.failed_pages.clear();
        if self.document.is_some() {
            self.page_scroll
                .scroll_to_item(self.page_scroll.top_item(), ScrollStrategy::Nearest);
        }
        cx.notify();
    }

    fn zoom_by(&mut self, factor: f32, cx: &mut Context<Self>) {
        self.set_zoom(self.zoom * factor, cx);
    }

    fn fit_zoom(&self, window: &Window, fit_page: bool) -> Option<f32> {
        let document = self.document.as_ref()?;
        let page = document.page_sizes.get(
            self.page_scroll
                .top_item()
                .min(document.page_sizes.len().saturating_sub(1)),
        )?;
        if page.width_pt <= 0.0 || page.height_pt <= 0.0 {
            return None;
        }
        let bounds = window.bounds();
        let available_width =
            (bounds.size.width.as_f32() - theme::SIDEBAR_WIDTH - theme::PAGE_GUTTER * 2.0 - 48.0)
                .max(120.0);
        let width_zoom = available_width / page.width_pt;
        if fit_page {
            let available_height = (bounds.size.height.as_f32() - 170.0).max(160.0);
            Some(width_zoom.min(available_height / page.height_pt))
        } else {
            Some(width_zoom)
        }
    }

    fn request_page_render(&mut self, page: u32, scale_bucket: u32, cx: &mut Context<Self>) {
        let Some(engine) = self.engine.clone() else {
            return;
        };
        let Some(doc) = self.current_doc else {
            return;
        };
        if self
            .page_images
            .get(&page)
            .is_some_and(|cached| cached.scale_bucket == scale_bucket)
            || self
                .pending_pages
                .get(&page)
                .is_some_and(|(bucket, _)| *bucket == scale_bucket)
            || self.failed_pages.contains_key(&(page, scale_bucket))
        {
            return;
        }

        let ticket = engine.begin_render(doc, page);
        let request_id = ticket.id();
        self.pending_pages
            .insert(page, (scale_bucket, ticket.clone()));
        let view = cx.entity().downgrade();
        let scale = scale_bucket as f32 / 100.0;
        cx.spawn(async move |_, cx| {
            let result = engine.render_page_with_ticket(ticket, scale).await;
            let result = match result {
                Ok(Some(bitmap)) => match cx
                    .background_spawn(async move { make_render_image(bitmap) })
                    .await
                {
                    Ok(image) => Ok(image),
                    Err(error) => Err(error.to_string()),
                },
                Ok(None) => {
                    view.update(cx, |workspace, cx| {
                        workspace.finish_page_request(page, scale_bucket, request_id);
                        cx.notify();
                    })
                    .ok();
                    return;
                }
                Err(error) => Err(error.to_string()),
            };

            view.update(cx, |workspace, cx| {
                let is_current =
                    workspace
                        .pending_pages
                        .get(&page)
                        .is_some_and(|(bucket, ticket)| {
                            *bucket == scale_bucket && ticket.id() == request_id
                        });
                if !is_current {
                    return;
                }
                workspace.pending_pages.remove(&page);
                match result {
                    Ok(image) if workspace.current_doc == Some(doc) => {
                        workspace.next_image_use = workspace.next_image_use.wrapping_add(1);
                        if let Some(previous) = workspace.page_images.insert(
                            page,
                            CachedImage {
                                image,
                                scale_bucket,
                                last_used: workspace.next_image_use,
                            },
                        ) {
                            workspace.retired_images.push(previous.image);
                        }
                        workspace.failed_pages.remove(&(page, scale_bucket));
                        workspace.evict_page_images();
                    }
                    Ok(_) => {}
                    Err(error) => {
                        workspace.failed_pages.insert((page, scale_bucket), error);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn finish_page_request(&mut self, page: u32, scale_bucket: u32, request_id: u64) {
        if self
            .pending_pages
            .get(&page)
            .is_some_and(|(bucket, ticket)| *bucket == scale_bucket && ticket.id() == request_id)
        {
            self.pending_pages.remove(&page);
        }
    }

    fn request_thumbnail(&mut self, page: u32, cx: &mut Context<Self>) {
        if self.thumbnail_images.contains_key(&page)
            || self.pending_thumbnails.contains_key(&page)
            || self.failed_thumbnails.contains(&page)
        {
            return;
        }
        let (Some(engine), Some(doc)) = (self.engine.clone(), self.current_doc) else {
            return;
        };
        let ticket = engine.begin_thumbnail(doc, page);
        let request_id = ticket.id();
        self.pending_thumbnails.insert(page, ticket.clone());
        let view = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            let result = engine.thumbnail_with_ticket(ticket, 176).await;
            let result = match result {
                Ok(Some(bitmap)) => match cx
                    .background_spawn(async move { make_render_image(bitmap) })
                    .await
                {
                    Ok(image) => Ok(Some(image)),
                    Err(error) => Err(error.to_string()),
                },
                Ok(None) => Ok(None),
                Err(error) => Err(error.to_string()),
            };
            view.update(cx, |workspace, cx| {
                let is_current = workspace
                    .pending_thumbnails
                    .get(&page)
                    .is_some_and(|ticket| ticket.id() == request_id);
                if !is_current {
                    return;
                }
                workspace.pending_thumbnails.remove(&page);
                if workspace.current_doc == Some(doc) {
                    match result {
                        Ok(Some(image)) => {
                            workspace.next_image_use = workspace.next_image_use.wrapping_add(1);
                            workspace.thumbnail_images.insert(
                                page,
                                CachedImage {
                                    image,
                                    scale_bucket: 0,
                                    last_used: workspace.next_image_use,
                                },
                            );
                            workspace.evict_thumbnail_images();
                        }
                        Ok(None) => {}
                        Err(error) => {
                            tracing::warn!(page, %error, "could not render PDF thumbnail");
                            workspace.failed_thumbnails.insert(page);
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn cancel_offscreen_page_requests(&mut self, visible: &std::ops::Range<usize>) {
        let keep_start = visible.start.saturating_sub(1) as u32;
        let keep_end = visible.end.saturating_add(1) as u32;
        let stale: Vec<_> = self
            .pending_pages
            .iter()
            .filter_map(|(page, (_, ticket))| {
                ((*page < keep_start) || (*page >= keep_end)).then_some((*page, ticket.clone()))
            })
            .collect();
        for (page, ticket) in stale {
            ticket.cancel();
            self.pending_pages.remove(&page);
        }
    }

    fn cancel_offscreen_thumbnail_requests(&mut self) {
        let page_start = self.visible_pages.start.saturating_sub(1);
        let page_end = self.visible_pages.end.saturating_add(1);
        let thumb_start = self.visible_thumbnails.start.saturating_sub(1);
        let thumb_end = self.visible_thumbnails.end.saturating_add(1);
        let stale: Vec<_> = self
            .pending_thumbnails
            .iter()
            .filter_map(|(page, ticket)| {
                let page_index = *page as usize;
                let needed_for_viewer = (page_start..page_end).contains(&page_index);
                let needed_for_sidebar = (thumb_start..thumb_end).contains(&page_index);
                (!needed_for_viewer && !needed_for_sidebar).then_some((*page, ticket.clone()))
            })
            .collect();
        for (page, ticket) in stale {
            ticket.cancel();
            self.pending_thumbnails.remove(&page);
        }
    }

    fn evict_page_images(&mut self) {
        let limit = MAX_PAGE_TEXTURES.max(self.visible_pages.len().saturating_add(2));
        while self.page_images.len() > limit {
            let candidate = self
                .page_images
                .iter()
                .min_by_key(|(_, cached)| cached.last_used)
                .map(|(page, _)| *page);
            let Some(page) = candidate else { break };
            if let Some(cached) = self.page_images.remove(&page) {
                self.retired_images.push(cached.image);
            }
        }
    }

    fn evict_thumbnail_images(&mut self) {
        while self.thumbnail_images.len() > MAX_THUMBNAIL_TEXTURES {
            let candidate = self
                .thumbnail_images
                .iter()
                .min_by_key(|(_, cached)| cached.last_used)
                .map(|(page, _)| *page);
            let Some(page) = candidate else { break };
            if let Some(cached) = self.thumbnail_images.remove(&page) {
                self.retired_images.push(cached.image);
            }
        }
    }

    fn clear_document_images(&mut self) {
        for (_, (_, ticket)) in self.pending_pages.drain() {
            ticket.cancel();
        }
        for (_, ticket) in self.pending_thumbnails.drain() {
            ticket.cancel();
        }
        self.failed_thumbnails.clear();
        for (_, cached) in self.page_images.drain() {
            self.retired_images.push(cached.image);
        }
        for (_, cached) in self.thumbnail_images.drain() {
            self.retired_images.push(cached.image);
        }
        self.failed_pages.clear();
    }

    fn page_row(&mut self, page: usize, width: f32, height: f32, scale_bucket: u32) -> Div {
        self.next_image_use = self.next_image_use.wrapping_add(1);
        let now = self.next_image_use;
        let page_image = self.page_images.get_mut(&(page as u32)).map(|cached| {
            cached.last_used = now;
            cached.image.clone()
        });
        let thumbnail = self.thumbnail_images.get_mut(&(page as u32)).map(|cached| {
            cached.last_used = now;
            cached.image.clone()
        });
        let image = page_image.or(thumbnail);
        let error = self.failed_pages.get(&(page as u32, scale_bucket));
        let row_height = height + PAGE_GAP * 2.0;
        let page_surface = div()
            .id(format!("pdf-page-{page}"))
            .relative()
            .flex()
            .flex_shrink_0()
            .w(px(width.max(1.0)))
            .h(px(height.max(1.0)))
            .items_center()
            .justify_center()
            .bg(gpui_kit::rgb(0xffffff))
            .shadow_lg()
            .child(if let Some(image) = image {
                img(image).size_full().into_any_element()
            } else if let Some(error) = error {
                div()
                    .p_4()
                    .text_sm()
                    .text_color(theme::secondary_text())
                    .child(format!("Could not render page {}: {error}", page + 1))
                    .into_any_element()
            } else {
                div()
                    .text_sm()
                    .text_color(gpui_kit::rgb(0x6e7784))
                    .child("Rendering page…")
                    .into_any_element()
            });
        div()
            .w_full()
            .h(px(row_height))
            .flex()
            .items_center()
            .justify_center()
            .child(page_surface)
    }

    fn thumbnail_row(&mut self, page: usize, cx: &mut Context<Self>) -> Button {
        self.request_thumbnail(page as u32, cx);
        self.next_image_use = self.next_image_use.wrapping_add(1);
        let image = self.thumbnail_images.get_mut(&(page as u32)).map(|cached| {
            cached.last_used = self.next_image_use;
            cached.image.clone()
        });
        let page_size = self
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
        Button::new(format!("thumbnail-{page}"))
            .ghost()
            .w_full()
            .h(px(THUMBNAIL_ROW_HEIGHT))
            .on_click(cx.listener(move |workspace, _, _, cx| {
                workspace
                    .page_scroll
                    .scroll_to_item(page, ScrollStrategy::Top);
                cx.notify();
            }))
            .child(
                v_flex()
                    .w_full()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .child(image_view)
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::secondary_text())
                            .child(format!("Page {}", page + 1)),
                    ),
            )
    }

    fn viewer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let Some(document) = self.document.as_ref() else {
            let message = self.pdfium_error.as_ref().map_or_else(
                || self.status.clone(),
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
        let zoom = self.zoom;
        let scale_factor = window.scale_factor();
        let display_sizes: Vec<_> = page_sizes
            .iter()
            .map(|(width, height)| (*width * zoom, *height * zoom))
            .collect();
        let item_sizes = Rc::new(
            display_sizes
                .iter()
                .map(|(width, height)| size(px(*width), px(*height + PAGE_GAP * 2.0)))
                .collect(),
        );
        let viewport_width =
            (window.bounds().size.width.as_f32() - theme::SIDEBAR_WIDTH).max(240.0);
        let max_page_width = display_sizes
            .iter()
            .map(|(width, _)| *width + PAGE_GAP * 2.0)
            .fold(0.0_f32, f32::max);
        let content_width = viewport_width.max(max_page_width);
        let view = cx.entity();
        let list = v_virtual_list(
            view,
            "pdf-pages",
            item_sizes,
            move |workspace, range, _window, cx| {
                workspace.visible_pages = range.clone();
                workspace.cancel_offscreen_page_requests(&range);
                workspace.cancel_offscreen_thumbnail_requests();
                let render_range = range.start.saturating_sub(1)
                    ..range.end.saturating_add(1).min(display_sizes.len());
                for page in render_range.clone() {
                    let (width_pt, height_pt) = page_sizes[page];
                    let scale = bounded_render_scale(width_pt, height_pt, zoom, scale_factor);
                    let scale_bucket = (scale * 100.0).round().max(1.0) as u32;
                    workspace.request_page_render(page as u32, scale_bucket, cx);
                    if !workspace.thumbnail_images.contains_key(&(page as u32)) {
                        workspace.request_thumbnail(page as u32, cx);
                    }
                }
                range
                    .map(|page| {
                        let (width, height) = display_sizes[page];
                        let (width_pt, height_pt) = page_sizes[page];
                        let scale = bounded_render_scale(width_pt, height_pt, zoom, scale_factor);
                        let scale_bucket = (scale * 100.0).round().max(1.0) as u32;
                        workspace.page_row(page, width, height, scale_bucket)
                    })
                    .collect()
            },
        )
        .track_scroll(&self.page_scroll)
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

    fn sidebar(&mut self, cx: &mut Context<Self>) -> Div {
        let mut sidebar = v_flex()
            .w(px(theme::SIDEBAR_WIDTH))
            .h_full()
            .min_h_0()
            .gap_2()
            .p_3()
            .bg(theme::sidebar_tint())
            .child(Label::new("Recent").text_color(theme::primary_text()));

        if self.recent_files.is_empty() {
            sidebar = sidebar.child(
                div()
                    .pb_2()
                    .text_xs()
                    .text_color(theme::secondary_text())
                    .child("Recently opened PDFs will appear here."),
            );
        } else {
            for path in self.recent_files.iter().take(4) {
                let path = path.clone();
                let label = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string());
                sidebar = sidebar.child(
                    Button::new(format!(
                        "recent-{}",
                        self.recent_files
                            .iter()
                            .position(|p| p == &path)
                            .unwrap_or(0)
                    ))
                    .ghost()
                    .w_full()
                    .label(label)
                    .on_click(cx.listener(move |workspace, _, _, cx| {
                        workspace.load_path(path.clone(), cx);
                    })),
                );
            }
        }

        sidebar = sidebar.child(Label::new("Pages").text_color(theme::primary_text()));
        let Some(document) = self.document.as_ref() else {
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
        let list = v_virtual_list(
            cx.entity(),
            "page-thumbnails",
            row_sizes,
            |workspace, range, _, cx| {
                workspace.visible_thumbnails = range.clone();
                workspace.cancel_offscreen_thumbnail_requests();
                range
                    .map(|page| workspace.thumbnail_row(page, cx))
                    .collect()
            },
        )
        .track_scroll(&self.thumbnail_scroll)
        .size_full();
        sidebar.child(div().flex_1().min_h_0().child(list))
    }

    fn open_shortcut(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        match key {
            "o" => self.open_dialog(window, cx),
            "+" | "=" => self.zoom_by(1.1, cx),
            "-" => self.zoom_by(1.0 / 1.1, cx),
            "0" => self.set_zoom(1.0, cx),
            "1" => {
                if let Some(zoom) = self.fit_zoom(window, false) {
                    self.set_zoom(zoom, cx);
                }
            }
            "2" => {
                if let Some(zoom) = self.fit_zoom(window, true) {
                    self.set_zoom(zoom, cx);
                }
            }
            _ => {}
        }
    }

    fn add_recent_file(&mut self, path: PathBuf) {
        self.recent_files.retain(|recent| recent != &path);
        self.recent_files.insert(0, path);
        self.recent_files.truncate(MAX_RECENT_FILES);
        write_recent_files(&self.recent_files);
    }
}

async fn open_pdf_for_view(
    engine: Engine,
    path: PathBuf,
    password: Option<String>,
    generation: u64,
    view: gpui_kit::WeakEntity<Workspace>,
    cx: &mut gpui_kit::AsyncApp,
) {
    let meta = match engine.open(path.clone(), password.clone()).await {
        Ok(meta) => meta,
        Err(PdfError::PasswordRequired) => {
            view.update(cx, |workspace, cx| {
                if workspace.open_generation == generation {
                    workspace.password_path = Some(path);
                    workspace.status = if password.is_some() {
                        "Incorrect password. Try again.".to_owned()
                    } else {
                        "This PDF is password protected.".to_owned()
                    };
                    cx.notify();
                }
            })
            .ok();
            return;
        }
        Err(error) => {
            view.update(cx, |workspace, cx| {
                if workspace.open_generation == generation {
                    workspace.password_path = None;
                    workspace.status = format!("Could not open {}: {error}", path.display());
                    cx.notify();
                }
            })
            .ok();
            return;
        }
    };

    if meta.page_count == 0 {
        let _ = engine.close(meta.id).await;
        view.update(cx, |workspace, cx| {
            if workspace.open_generation == generation {
                workspace.password_path = None;
                workspace.status = "This PDF has no pages.".to_owned();
                cx.notify();
            }
        })
        .ok();
        return;
    }

    let update_result = view.update(cx, |workspace, cx| {
        if workspace.open_generation != generation {
            return None;
        }
        let previous_doc = workspace.current_doc.replace(meta.id);
        workspace.clear_document_images();
        workspace.document = Some(meta.clone());
        workspace.password_path = None;
        workspace.visible_pages = 0..1;
        workspace.visible_thumbnails = 0..0;
        workspace.zoom = 1.0;
        workspace.status = format!(
            "{} — {} page{}",
            path.file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Untitled PDF".to_owned()),
            meta.page_count,
            if meta.page_count == 1 { "" } else { "s" }
        );
        workspace.add_recent_file(path);
        cx.notify();
        Some(previous_doc)
    });

    match update_result {
        Ok(Some(previous_doc)) => {
            if let Some(previous_doc) = previous_doc {
                let _ = engine.close(previous_doc).await;
            }
        }
        Ok(None) | Err(_) => {
            let _ = engine.close(meta.id).await;
        }
    }
}

fn bounded_render_scale(width_pt: f32, height_pt: f32, zoom: f32, scale_factor: f32) -> f32 {
    let width = width_pt.max(1.0);
    let height = height_pt.max(1.0);
    let side_limit = MAX_HI_RES_SIDE / width.max(height);
    let area_limit = (MAX_HI_RES_PIXELS / (width * height)).sqrt();
    (zoom * scale_factor)
        .min(side_limit)
        .min(area_limit)
        .max(0.01)
}

fn make_render_image(bitmap: Bitmap) -> Result<Arc<RenderImage>, String> {
    let image = ImageBuffer::<Rgba<u8>, _>::from_raw(bitmap.width, bitmap.height, bitmap.pixels)
        .ok_or_else(|| "PDFium returned an invalid page bitmap.".to_owned())?;
    Ok(Arc::new(RenderImage::new(vec![Frame::new(image)])))
}

fn fitted_thumbnail_size(width: f32, height: f32) -> (f32, f32) {
    if width <= 0.0 || height <= 0.0 {
        return (104.0, 136.0);
    }
    let scale = (112.0 / width).min(138.0 / height);
    (width * scale, height * scale)
}

fn recent_file_path() -> Option<PathBuf> {
    ProjectDirs::from("com", "Sanson", "SansonPDF")
        .map(|dirs| dirs.data_local_dir().join("recent.json"))
}

fn read_recent_files() -> Vec<PathBuf> {
    let Some(path) = recent_file_path() else {
        return Vec::new();
    };
    let Ok(bytes) = fs::read(path) else {
        return Vec::new();
    };
    serde_json::from_slice::<RecentFiles>(&bytes)
        .map(|recent| {
            recent
                .0
                .into_iter()
                .filter(|path| path.exists())
                .take(MAX_RECENT_FILES)
                .collect()
        })
        .unwrap_or_default()
}

fn write_recent_files(paths: &[PathBuf]) {
    let Some(file_path) = recent_file_path() else {
        return;
    };
    let Some(directory) = file_path.parent() else {
        return;
    };
    if fs::create_dir_all(directory).is_err() {
        return;
    }
    let Ok(bytes) = serde_json::to_vec(&RecentFiles(paths.to_vec())) else {
        return;
    };
    let _ = fs::write(file_path, bytes);
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for image in self.retired_images.drain(..) {
            let _ = window.drop_image(image);
        }

        let open_button = Button::new("open-pdf")
            .label("Open PDF")
            .on_click(cx.listener(|workspace, _, window, cx| workspace.open_dialog(window, cx)));
        let zoom_out = Button::new("zoom-out")
            .label("−")
            .on_click(cx.listener(|workspace, _, _, cx| workspace.zoom_by(1.0 / 1.1, cx)));
        let zoom_in = Button::new("zoom-in")
            .label("+")
            .on_click(cx.listener(|workspace, _, _, cx| workspace.zoom_by(1.1, cx)));
        let zoom_panel = div()
            .relative()
            .w(px(theme::GLASS_PANEL_WIDTH))
            .h(px(theme::GLASS_PANEL_HEIGHT))
            .rounded(px(theme::GLASS_PANEL_RADIUS))
            .overflow_hidden()
            .border_1()
            .border_color(theme::glass_border())
            .bg(theme::glass_tint())
            .child(
                Button::new("zoom-reset")
                    .ghost()
                    .w_full()
                    .h_full()
                    .text_color(theme::glass_text())
                    .label(format!("{:.0}%", self.zoom * 100.0))
                    .on_click(cx.listener(|workspace, _, _, cx| workspace.set_zoom(1.0, cx))),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left(px(12.0))
                    .right(px(12.0))
                    .h(px(1.0))
                    .bg(theme::glass_highlight()),
            );
        let fit_width = Button::new("fit-width")
            .ghost()
            .label("Fit width")
            .on_click(cx.listener(|workspace, _, window, cx| {
                if let Some(zoom) = workspace.fit_zoom(window, false) {
                    workspace.set_zoom(zoom, cx);
                }
            }));
        let fit_page = Button::new("fit-page")
            .ghost()
            .label("Fit page")
            .on_click(cx.listener(|workspace, _, window, cx| {
                if let Some(zoom) = workspace.fit_zoom(window, true) {
                    workspace.set_zoom(zoom, cx);
                }
            }));
        let page_indicator = self.document.as_ref().map(|document| {
            let page = self
                .page_scroll
                .top_item()
                .saturating_add(1)
                .min(document.page_count as usize);
            format!("{page} / {}", document.page_count)
        });

        let mut toolbar = h_flex()
            .w_full()
            .h(px(48.0))
            .items_center()
            .gap_2()
            .px_3()
            .bg(theme::chrome_tint())
            .child(open_button)
            .child(zoom_out)
            .child(zoom_panel)
            .child(zoom_in)
            .child(fit_width)
            .child(fit_page)
            .child(
                div()
                    .ml_2()
                    .text_xs()
                    .text_color(theme::secondary_text())
                    .child(self.status.clone()),
            );
        if let Some(indicator) = page_indicator {
            toolbar = toolbar.child(
                div()
                    .ml_auto()
                    .text_sm()
                    .text_color(theme::secondary_text())
                    .child(indicator),
            );
        }

        let sidebar = self.sidebar(cx);
        let viewer = self.viewer(window, cx);
        let body = h_flex()
            .flex_1()
            .min_h_0()
            .items_stretch()
            .child(sidebar)
            .child(viewer);

        let zoom_view = cx.entity().downgrade();
        let event_listener = canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                let zoom_view = zoom_view.clone();
                window.on_mouse_event::<gpui_kit::ScrollEvent>(move |event, phase, _, app| {
                    if phase == DispatchPhase::Capture
                        && (event.modifiers.control || event.modifiers.platform)
                    {
                        let delta = match event.delta {
                            ScrollDelta::Pixels(delta) => delta.y.as_f32(),
                            ScrollDelta::Lines(delta) => delta.y * 40.0,
                        };
                        zoom_view
                            .update(app, |workspace, cx| {
                                workspace.zoom_by((-delta / 600.0).exp(), cx);
                            })
                            .ok();
                        app.stop_propagation();
                    }
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .w(px(0.0))
        .h(px(0.0));

        let mut root = v_flex()
            .id("sanson-workspace")
            .size_full()
            .track_focus(&self.focus_handle)
            .bg(theme::chrome_tint())
            .child(event_listener)
            .child(
                TitleBar::new().bg(theme::chrome_tint()).child(
                    h_flex()
                        .w_full()
                        .child(Label::new("Sanson PDF").text_color(theme::primary_text())),
                ),
            )
            .child(toolbar)
            .child(body);

        let drop_view = cx.entity().downgrade();
        root = root.on_drop::<gpui_kit::ExternalPaths>(move |paths, _, app| {
            if let Some(path) = paths.paths().first().cloned() {
                drop_view
                    .update(app, |workspace, cx| workspace.load_path(path, cx))
                    .ok();
            }
        });

        if self.password_path.is_some() {
            let prompt =
                v_flex()
                    .w(px(360.0))
                    .gap_3()
                    .p_5()
                    .rounded(px(16.0))
                    .border_1()
                    .border_color(theme::glass_border())
                    .bg(theme::sidebar_tint())
                    .shadow_lg()
                    .child(Label::new("Password required").text_color(theme::primary_text()))
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme::secondary_text())
                            .child("Enter the password to open this PDF."),
                    )
                    .child(Input::new(&self.password_input).mask_toggle())
                    .child(
                        h_flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                Button::new("password-cancel")
                                    .ghost()
                                    .label("Cancel")
                                    .on_click(cx.listener(|workspace, _, _, cx| {
                                        workspace.open_generation =
                                            workspace.open_generation.wrapping_add(1);
                                        workspace.password_path = None;
                                        cx.notify();
                                    })),
                            )
                            .child(Button::new("password-submit").label("Open").on_click(
                                cx.listener(|workspace, _, window, cx| {
                                    workspace.submit_password(window, cx)
                                }),
                            )),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::secondary_text())
                            .child(self.status.clone()),
                    );
            root = root.child(
                div()
                    .absolute()
                    .top_0()
                    .right_0()
                    .bottom_0()
                    .left_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(gpui_kit::hsla(220.0, 0.2, 0.08, 0.45))
                    .child(prompt),
            );
        }

        let key_view = cx.entity().downgrade();
        root.on_key_down(move |event, window, app| {
            let modifiers = event.keystroke.modifiers;
            if !modifiers.control && !modifiers.platform {
                return;
            }
            let key = event.keystroke.key.clone();
            key_view
                .update(app, |workspace, cx| {
                    workspace.open_shortcut(&key, window, cx)
                })
                .ok();
        })
        .on_pinch(
            cx.listener(|workspace, event: &gpui_kit::PinchEvent, _, cx| {
                workspace.zoom_by(event.delta.exp(), cx);
            }),
        )
    }
}
