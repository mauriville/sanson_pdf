//! Native frontend bindings for the Sanson PDF engine.

use std::{path::PathBuf, sync::Arc};

use sanson_core::{Engine, PdfError, RenderTicket, session};

mod tools;
pub use tools::*;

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

impl From<sanson_core::DocMeta> for DocumentInfo {
    fn from(meta: sanson_core::DocMeta) -> Self {
        Self {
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
        }
    }
}

#[derive(uniffi::Record)]
pub struct SessionInfo {
    pub document: DocumentInfo,
    pub revision: u64,
    pub page_revision: u64,
    pub undo_label: Option<String>,
    pub redo_label: Option<String>,
    pub fields: Vec<FormField>,
}

impl From<sanson_core::SessionInfo> for SessionInfo {
    fn from(info: sanson_core::SessionInfo) -> Self {
        Self {
            document: info.document.into(),
            revision: info.revision,
            page_revision: info.page_revision,
            undo_label: info.undo_label.map(str::to_owned),
            redo_label: info.redo_label.map(str::to_owned),
            fields: info.fields.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(uniffi::Record)]
pub struct FieldId {
    pub page_index: u32,
    pub annotation_index: u32,
}

#[derive(uniffi::Record)]
pub struct FieldBounds {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

#[derive(uniffi::Enum)]
pub enum FormFieldKind {
    Text,
    Checkbox,
    RadioButton,
    ComboBox,
    ListBox,
    PushButton,
    Signature,
    Unknown,
}

#[derive(uniffi::Enum)]
pub enum FieldValue {
    Text { value: String },
    Checked { value: bool },
    Selected { index: u32 },
}

#[derive(uniffi::Record)]
pub struct FormFieldOption {
    pub label: String,
    pub selected: bool,
}

#[derive(uniffi::Record)]
pub struct FormField {
    pub id: FieldId,
    pub name: String,
    pub kind: FormFieldKind,
    pub bounds: FieldBounds,
    pub value: String,
    pub checked: bool,
    pub options: Vec<FormFieldOption>,
    pub read_only: bool,
    pub required: bool,
    pub multiline: bool,
    pub password: bool,
}

impl From<sanson_core::FormField> for FormField {
    fn from(field: sanson_core::FormField) -> Self {
        use sanson_core::FormFieldKind as Kind;
        Self {
            id: FieldId {
                page_index: field.id.page_index,
                annotation_index: field.id.annotation_index,
            },
            name: field.name,
            kind: match field.kind {
                Kind::Text => FormFieldKind::Text,
                Kind::Checkbox => FormFieldKind::Checkbox,
                Kind::RadioButton => FormFieldKind::RadioButton,
                Kind::ComboBox => FormFieldKind::ComboBox,
                Kind::ListBox => FormFieldKind::ListBox,
                Kind::PushButton => FormFieldKind::PushButton,
                Kind::Signature => FormFieldKind::Signature,
                Kind::Unknown => FormFieldKind::Unknown,
            },
            bounds: FieldBounds {
                left: field.bounds.left,
                top: field.bounds.top,
                right: field.bounds.right,
                bottom: field.bounds.bottom,
            },
            value: field.value,
            checked: field.checked,
            options: field
                .options
                .into_iter()
                .map(|option| FormFieldOption {
                    label: option.label,
                    selected: option.selected,
                })
                .collect(),
            read_only: field.read_only,
            required: field.required,
            multiline: field.multiline,
            password: field.password,
        }
    }
}

#[derive(uniffi::Enum)]
pub enum PageEdit {
    Delete { pages: Vec<u32> },
    Rotate { pages: Vec<u32>, degrees: i32 },
    Reorder { order: Vec<u32> },
    Merge { other: String, insert_at: u32 },
}

#[derive(uniffi::Object)]
pub struct DocumentSession {
    session: sanson_core::DocumentSession,
}

#[uniffi::export]
impl DocumentSession {
    pub fn place_signature(
        &self,
        page: u32,
        png: Vec<u8>,
        bounds: FieldBounds,
    ) -> Result<SessionInfo, SansonError> {
        Ok(self
            .session
            .place_signature(
                page,
                png,
                sanson_core::geometry::UiRect {
                    left: bounds.left,
                    top: bounds.top,
                    right: bounds.right,
                    bottom: bounds.bottom,
                },
            )?
            .into())
    }
    pub fn set_field(&self, field: FieldId, value: FieldValue) -> Result<SessionInfo, SansonError> {
        let field = sanson_core::FieldId {
            page_index: field.page_index,
            annotation_index: field.annotation_index,
        };
        let value = match value {
            FieldValue::Text { value } => sanson_core::FieldValue::Text(value),
            FieldValue::Checked { value } => sanson_core::FieldValue::Checked(value),
            FieldValue::Selected { index } => sanson_core::FieldValue::Selected(index),
        };
        Ok(self.session.set_field(field, value)?.into())
    }

    pub fn flatten_forms(&self) -> Result<SessionInfo, SansonError> {
        Ok(self.session.flatten_forms()?.into())
    }

    pub fn info(&self) -> SessionInfo {
        self.session.info().into()
    }

    pub fn apply(&self, edit: PageEdit) -> Result<SessionInfo, SansonError> {
        let edit = match edit {
            PageEdit::Delete { pages } => sanson_core::PageEdit::Delete { pages },
            PageEdit::Rotate { pages, degrees } => sanson_core::PageEdit::Rotate { pages, degrees },
            PageEdit::Reorder { order } => sanson_core::PageEdit::Reorder { order },
            PageEdit::Merge { other, insert_at } => sanson_core::PageEdit::Merge {
                other: PathBuf::from(other),
                insert_at,
            },
        };
        Ok(self.session.apply(edit)?.into())
    }

    pub fn undo(&self) -> Result<SessionInfo, SansonError> {
        Ok(self.session.undo()?.into())
    }

    pub fn redo(&self) -> Result<SessionInfo, SansonError> {
        Ok(self.session.redo()?.into())
    }

    pub fn extract(&self, pages: Vec<u32>, path: String) -> Result<(), SansonError> {
        Ok(self.session.extract(pages, PathBuf::from(path))?)
    }

    pub fn save(&self, path: String) -> Result<SessionInfo, SansonError> {
        Ok(self.session.save(PathBuf::from(path))?.into())
    }

    pub fn write_copy(&self, path: String) -> Result<u64, SansonError> {
        Ok(self.session.write_copy(PathBuf::from(path))?)
    }

    pub fn mark_saved(&self, content: u64, path: String) {
        self.session.mark_saved(content, PathBuf::from(path));
    }
}

#[uniffi::export]
pub fn clean_signature(image: Vec<u8>) -> Result<Vec<u8>, SansonError> {
    Ok(sanson_core::remove_white_background(&image, 224)?)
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
        Ok(self
            .engine
            .open(PathBuf::from(path), password)
            .await?
            .into())
    }

    pub async fn open_session(
        &self,
        path: String,
        password: Option<String>,
    ) -> Result<Arc<DocumentSession>, SansonError> {
        let session =
            sanson_core::DocumentSession::open(self.engine.clone(), PathBuf::from(path), password)
                .await?;
        Ok(Arc::new(DocumentSession { session }))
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
