//! Native frontend bindings for the Sanson PDF engine.

use std::{path::PathBuf, sync::Arc};

use sanson_core::{Engine, PdfError, RenderTicket, session};

uniffi::setup_scaffolding!();

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum SansonError {
    #[error("The PDF requires a password.")]
    PasswordRequired,
    #[error("{message}")]
    OperationFailed { message: String },
}

impl From<PdfError> for SansonError {
    fn from(error: PdfError) -> Self {
        match error {
            PdfError::PasswordRequired => Self::PasswordRequired,
            error => Self::OperationFailed {
                message: error.to_string(),
            },
        }
    }
}

#[derive(uniffi::Record)]
pub struct PageSize {
    pub width_pt: f32,
    pub height_pt: f32,
}

impl From<PageSize> for sanson_core::PageSize {
    fn from(size: PageSize) -> Self {
        Self {
            width_pt: size.width_pt,
            height_pt: size.height_pt,
        }
    }
}

#[derive(uniffi::Record)]
pub struct PageFrame {
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(uniffi::Object)]
pub struct PageLayout {
    layout: session::PageLayout,
}

#[uniffi::export]
impl PageLayout {
    #[uniffi::constructor]
    pub fn new(pages: Vec<PageSize>, zoom: f32, gap: f32) -> Arc<Self> {
        let sizes: Vec<_> = pages.into_iter().map(Into::into).collect();
        Arc::new(Self {
            layout: session::PageLayout::new(&sizes, zoom, gap),
        })
    }

    pub fn frames(&self) -> Vec<PageFrame> {
        self.layout
            .frames
            .iter()
            .map(|frame| PageFrame {
                top: frame.top,
                width: frame.width,
                height: frame.height,
            })
            .collect()
    }

    pub fn width(&self) -> f32 {
        self.layout.width
    }

    pub fn height(&self) -> f32 {
        self.layout.height
    }

    /// Half-open range: zero-based start page and page count.
    pub fn visible_pages(&self, top: f32, height: f32) -> VisiblePages {
        let range = self.layout.visible_pages(top, height);
        VisiblePages {
            start: range.start as u32,
            count: range.len() as u32,
        }
    }
}

#[derive(uniffi::Record)]
pub struct VisiblePages {
    pub start: u32,
    pub count: u32,
}

#[uniffi::export]
pub fn clamp_zoom(zoom: f32) -> f32 {
    session::clamp_zoom(zoom)
}

#[uniffi::export]
pub fn fit_zoom(page: PageSize, width: f32, height: Option<f32>) -> Option<f32> {
    session::fit_zoom(page.into(), width, height).map(session::clamp_zoom)
}

#[uniffi::export]
pub fn render_bucket(scale: f32) -> u32 {
    session::render_bucket(scale)
}

#[derive(uniffi::Record)]
pub struct DocumentInfo {
    pub id: u64,
    pub page_count: u32,
    pub page_sizes: Vec<PageSize>,
    pub dirty: bool,
    pub encrypted: bool,
}

#[derive(uniffi::Record)]
pub struct PageBitmap {
    pub width: u32,
    pub height: u32,
    /// Tightly packed BGRA pixels.
    pub pixels: Vec<u8>,
}

#[derive(Clone, Copy, uniffi::Enum)]
pub enum RenderOptions {
    Page { scale: f32 },
    Thumbnail { max_px: u32 },
}

#[derive(uniffi::Object)]
pub struct RenderRequest {
    engine: Engine,
    ticket: RenderTicket,
    options: RenderOptions,
}

#[uniffi::export]
impl RenderRequest {
    /// Renders this request once. Returns no bitmap if cancelled or superseded.
    pub async fn render(&self) -> Result<Option<PageBitmap>, SansonError> {
        let bitmap = match self.options {
            RenderOptions::Page { scale } => {
                self.engine
                    .render_page_with_ticket(self.ticket.clone(), scale)
                    .await?
            }
            RenderOptions::Thumbnail { max_px } => {
                self.engine
                    .thumbnail_with_ticket(self.ticket.clone(), max_px)
                    .await?
            }
        };
        Ok(bitmap.map(|bitmap| PageBitmap {
            width: bitmap.width,
            height: bitmap.height,
            pixels: bitmap.pixels,
        }))
    }

    pub fn cancel(&self) {
        self.ticket.cancel();
    }
}

impl Drop for RenderRequest {
    fn drop(&mut self) {
        self.ticket.cancel();
    }
}

#[derive(uniffi::Object)]
pub struct PdfEngine {
    engine: Engine,
}

#[uniffi::export]
impl PdfEngine {
    /// Pass no path to use the normal app bundle and system library lookup.
    #[uniffi::constructor]
    pub fn new(pdfium_library: Option<String>) -> Result<Arc<Self>, SansonError> {
        let engine = match pdfium_library {
            Some(path) => Engine::start_with_pdfium(PathBuf::from(path))?,
            None => Engine::start()?,
        };
        Ok(Arc::new(Self { engine }))
    }

    pub async fn open(
        &self,
        path: String,
        password: Option<String>,
    ) -> Result<DocumentInfo, SansonError> {
        let meta = self.engine.open(PathBuf::from(path), password).await?;
        Ok(DocumentInfo {
            id: meta.id,
            page_count: meta.page_count,
            page_sizes: meta
                .page_sizes
                .into_iter()
                .map(|size| PageSize {
                    width_pt: size.width_pt,
                    height_pt: size.height_pt,
                })
                .collect(),
            dirty: meta.dirty,
            encrypted: meta.encrypted,
        })
    }

    /// Page indices are zero-based. Starting a request supersedes an older
    /// request for the same document, page, and render kind.
    pub fn begin_render(&self, doc: u64, page: u32, options: RenderOptions) -> Arc<RenderRequest> {
        let ticket = match options {
            RenderOptions::Page { .. } => self.engine.begin_render(doc, page),
            RenderOptions::Thumbnail { .. } => self.engine.begin_thumbnail(doc, page),
        };
        Arc::new(RenderRequest {
            engine: self.engine.clone(),
            ticket,
            options,
        })
    }

    pub async fn close(&self, doc: u64) -> Result<(), SansonError> {
        Ok(self.engine.close(doc).await?)
    }
}

#[uniffi::export]
pub fn parse_page_range(input: String, page_count: u32) -> Result<Vec<u32>, SansonError> {
    Ok(sanson_core::parse_page_range(&input, page_count)?)
}

#[uniffi::export]
pub fn bounded_render_scale(width_pt: f32, height_pt: f32, zoom: f32, scale_factor: f32) -> f32 {
    sanson_core::session::bounded_render_scale(width_pt, height_pt, zoom, scale_factor)
}

#[uniffi::export]
pub fn page_order_after_drop(page_count: u32, dragged: Vec<u32>, target: u32) -> Option<Vec<u32>> {
    sanson_core::session::page_order_after_drop(page_count, &dragged, target)
}
