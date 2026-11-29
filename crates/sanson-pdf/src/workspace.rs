use std::{path::PathBuf, sync::Arc};

use gpui_kit::{
    AppContext as _, Context, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    RenderImage, Styled as _, Window,
    component::{TitleBar, button::Button, h_flex, label::Label, v_flex},
    div, px,
};
use image::{
    Frame, ImageBuffer, Rgba,
    imageops::{self, FilterType},
};
use sanson_core::{Bitmap, DocId, Engine};

use crate::{theme, viewer::document_canvas};

const INITIAL_RENDER_SCALE: f32 = 0.75;
const GLASS_SOURCE_SCALE: u32 = 8;

pub struct Workspace {
    engine: Option<Engine>,
    current_doc: Option<DocId>,
    page_image: Option<Arc<RenderImage>>,
    glass_backdrop: Option<Arc<RenderImage>>,
    retired_images: Vec<Arc<RenderImage>>,
    page_width: u32,
    page_height: u32,
    status: String,
    pdfium_error: Option<String>,
}

impl Workspace {
    pub fn new(
        engine: Option<Engine>,
        pdfium_error: Option<String>,
        initial_path: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) -> Self {
        let status = if pdfium_error.is_some() {
            "PDFium is missing. Install it with the script in scripts/.".to_owned()
        } else {
            "Open a PDF to get started.".to_owned()
        };
        let mut workspace = Self {
            engine,
            current_doc: None,
            page_image: None,
            glass_backdrop: None,
            retired_images: Vec::new(),
            page_width: 0,
            page_height: 0,
            status,
            pdfium_error,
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

        self.status = format!("Opening {}…", path.display());
        cx.notify();

        let view = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            if let Err(error) = load_pdf_for_view(engine, path, view.clone(), cx).await {
                view.update(cx, |workspace, cx| {
                    workspace.status = error;
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }
}

async fn load_pdf_for_view(
    engine: Engine,
    path: PathBuf,
    view: gpui_kit::WeakEntity<Workspace>,
    cx: &mut gpui_kit::AsyncApp,
) -> Result<(), String> {
    let meta = engine
        .open(path.clone(), None)
        .await
        .map_err(|error| format!("Could not open {}: {error}", path.display()))?;
    if meta.page_count == 0 {
        let _ = engine.close(meta.id).await;
        return Err("This PDF has no pages.".to_owned());
    }
    let bitmap = match engine.render_page(meta.id, 0, INITIAL_RENDER_SCALE).await {
        Ok(bitmap) => bitmap,
        Err(error) => {
            let _ = engine.close(meta.id).await;
            return Err(format!("Could not render the first page: {error}"));
        }
    };
    let images = match cx
        .background_spawn(async move { make_render_images(bitmap) })
        .await
    {
        Ok(images) => images,
        Err(error) => {
            let _ = engine.close(meta.id).await;
            return Err(error);
        }
    };

    let update_result = view
        .update(cx, |workspace, cx| {
            let previous_doc = workspace.current_doc.replace(meta.id);
            if let Some(old) = workspace.page_image.take() {
                workspace.retired_images.push(old);
            }
            if let Some(old) = workspace.glass_backdrop.take() {
                workspace.retired_images.push(old);
            }
            workspace.page_width = images.width;
            workspace.page_height = images.height;
            workspace.page_image = Some(images.page);
            workspace.glass_backdrop = Some(images.glass);
            workspace.status = format!(
                "{} — {} page{}",
                path.file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "Untitled PDF".to_owned()),
                meta.page_count,
                if meta.page_count == 1 { "" } else { "s" }
            );
            cx.notify();
            previous_doc
        })
        .map_err(|error| error.to_string());
    let previous_doc = match update_result {
        Ok(previous_doc) => previous_doc,
        Err(error) => {
            let _ = engine.close(meta.id).await;
            return Err(error);
        }
    };
    if let Some(previous_doc) = previous_doc {
        let _ = engine.close(previous_doc).await;
    }

    Ok(())
}

struct RenderedImages {
    page: Arc<RenderImage>,
    glass: Arc<RenderImage>,
    width: u32,
    height: u32,
}

fn make_render_images(bitmap: Bitmap) -> Result<RenderedImages, String> {
    let page = ImageBuffer::<Rgba<u8>, _>::from_raw(bitmap.width, bitmap.height, bitmap.pixels)
        .ok_or_else(|| "PDFium returned an invalid page bitmap.".to_owned())?;

    let page_image = Arc::new(RenderImage::new(vec![Frame::new(page.clone())]));

    let scaled_width = (page.width() / GLASS_SOURCE_SCALE).max(1);
    let scaled_height = (page.height() / GLASS_SOURCE_SCALE).max(1);
    let downscaled = imageops::resize(&page, scaled_width, scaled_height, FilterType::Triangle);
    let blurred = imageops::blur(&downscaled, 8.0);
    let crop_width = (theme::GLASS_PANEL_WIDTH / GLASS_SOURCE_SCALE as f32)
        .ceil()
        .max(1.0) as u32;
    let crop_height = (theme::GLASS_PANEL_HEIGHT / GLASS_SOURCE_SCALE as f32)
        .ceil()
        .max(1.0) as u32;
    let margin = (theme::PAGE_GUTTER / GLASS_SOURCE_SCALE as f32).ceil() as u32;
    let crop_x = scaled_width.saturating_sub(crop_width.saturating_add(margin));
    let crop_y = margin.min(scaled_height.saturating_sub(crop_height));
    let crop_width = crop_width.min(scaled_width.saturating_sub(crop_x)).max(1);
    let crop_height = crop_height.min(scaled_height.saturating_sub(crop_y)).max(1);
    let crop = imageops::crop_imm(&blurred, crop_x, crop_y, crop_width, crop_height).to_image();
    let glass_image = Arc::new(RenderImage::new(vec![Frame::new(crop)]));

    Ok(RenderedImages {
        page: page_image,
        glass: glass_image,
        width: bitmap.width,
        height: bitmap.height,
    })
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for image in self.retired_images.drain(..) {
            let _ = window.drop_image(image);
        }

        let weak = cx.entity().downgrade();
        let engine = self.engine.clone();
        let open_button = Button::new("open-pdf")
            .label("Open PDF")
            .on_click(move |_, _, cx| {
                let Some(engine) = engine.clone() else { return };
                let paths = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: Some("Open".into()),
                });
                let view = weak.clone();
                cx.spawn(async move |cx| {
                    if let Ok(Ok(Some(paths))) = paths.await
                        && let Some(path) = paths.into_iter().next()
                        && let Err(error) = load_pdf_for_view(engine, path, view.clone(), cx).await
                    {
                        view.update(cx, |workspace, cx| {
                            workspace.status = error;
                            cx.notify();
                        })
                        .ok();
                    }
                })
                .detach();
            });

        let status = if let Some(error) = self.pdfium_error.as_ref() {
            format!("PDFium was not found. Run scripts/get-pdfium for this platform.\n\n{error}")
        } else {
            self.status.clone()
        };

        v_flex()
            .id("sanson-workspace")
            .size_full()
            .bg(theme::chrome_tint())
            .child(
                TitleBar::new().bg(theme::chrome_tint()).child(
                    h_flex()
                        .w_full()
                        .child(Label::new("Sanson PDF").text_color(theme::primary_text())),
                ),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .child(
                        v_flex()
                            .w(px(theme::SIDEBAR_WIDTH))
                            .h_full()
                            .gap_3()
                            .p_4()
                            .bg(theme::sidebar_tint())
                            .child(Label::new("Pages").text_color(theme::primary_text()))
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(theme::secondary_text())
                                    .child("Thumbnails arrive in M1."),
                            )
                            .child(open_button),
                    )
                    .child(document_canvas(
                        self.page_image.clone(),
                        self.glass_backdrop.clone(),
                        self.page_width,
                        self.page_height,
                        &status,
                    )),
            )
    }
}
