use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

use crossbeam_channel::Sender;
use futures::channel::oneshot;

use crate::{FieldId, FieldValue, FormField, PdfError, geometry::UiRect, worker::Command};

pub type DocId = u64;
type RenderVersions = HashMap<(DocId, u32, RenderKind), u64>;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum RenderKind {
    Page,
    Thumbnail,
}

#[derive(Clone, Debug)]
pub struct DocMeta {
    pub id: DocId,
    pub page_count: u32,
    pub page_sizes: Vec<PageSize>,
    pub dirty: bool,
    pub encrypted: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageSize {
    pub width_pt: f32,
    pub height_pt: f32,
}

#[derive(Clone, Debug)]
pub struct Bitmap {
    pub width: u32,
    pub height: u32,
    /// BGRA pixels, as expected by GPUI's `RenderImage`.
    pub pixels: Vec<u8>,
}

#[derive(Clone, Debug)]
pub(crate) struct ExtractedTextLine {
    pub text: String,
    pub font_size: f32,
    pub baseline_y: f32,
}

#[derive(Clone)]
pub struct Engine {
    tx: Sender<Command>,
    render_versions: Arc<Mutex<RenderVersions>>,
    next_render_version: Arc<AtomicU64>,
}

/// Cancellation token for a queued or in-progress page render.
#[derive(Clone, Debug)]
pub struct RenderTicket {
    doc: DocId,
    page: u32,
    kind: RenderKind,
    version: u64,
    versions: Arc<Mutex<RenderVersions>>,
}

impl RenderTicket {
    pub fn id(&self) -> u64 {
        self.version
    }

    pub(crate) fn is_current(&self) -> bool {
        self.versions
            .lock()
            .map(|versions| versions.get(&(self.doc, self.page, self.kind)) == Some(&self.version))
            .unwrap_or(false)
    }

    fn finish(&self) {
        if let Ok(mut versions) = self.versions.lock()
            && versions.get(&(self.doc, self.page, self.kind)) == Some(&self.version)
        {
            versions.remove(&(self.doc, self.page, self.kind));
        }
    }

    pub fn cancel(&self) {
        if let Ok(mut versions) = self.versions.lock()
            && versions.get(&(self.doc, self.page, self.kind)) == Some(&self.version)
        {
            versions.remove(&(self.doc, self.page, self.kind));
        }
    }
}

impl Engine {
    /// Starts a single PDFium worker. PDFium and every document remain on that thread.
    pub fn start() -> Result<Self, PdfError> {
        Self::start_worker(None)
    }

    /// Starts the worker with a specific PDFium library instead of searching for one.
    pub fn start_with_pdfium(library: PathBuf) -> Result<Self, PdfError> {
        Self::start_worker(Some(library))
    }

    fn start_worker(library: Option<PathBuf>) -> Result<Self, PdfError> {
        Ok(Self {
            tx: crate::worker::start_worker(library)?,
            render_versions: Arc::new(Mutex::new(HashMap::new())),
            next_render_version: Arc::new(AtomicU64::new(1)),
        })
    }

    pub async fn open(&self, path: PathBuf, password: Option<String>) -> Result<DocMeta, PdfError> {
        let (reply, response) = oneshot::channel();
        self.tx
            .send(Command::Open {
                path,
                password,
                reply,
            })
            .map_err(|_| PdfError::WorkerStopped)?;
        response.await.map_err(|_| PdfError::WorkerStopped)?
    }

    pub async fn render_page(&self, doc: DocId, page: u32, scale: f32) -> Result<Bitmap, PdfError> {
        let (reply, response) = oneshot::channel();
        self.tx
            .send(Command::RenderPage {
                doc,
                page,
                scale,
                ticket: None,
                reply,
            })
            .map_err(|_| PdfError::WorkerStopped)?;
        response
            .await
            .map_err(|_| PdfError::WorkerStopped)??
            .ok_or(PdfError::RenderCancelled)
    }

    /// Starts a cancellable render request. If a newer ticket is issued for the
    /// same page, or this ticket is cancelled, the worker skips it when possible.
    pub fn begin_render(&self, doc: DocId, page: u32) -> RenderTicket {
        self.begin_ticket(doc, page, RenderKind::Page)
    }

    pub fn begin_thumbnail(&self, doc: DocId, page: u32) -> RenderTicket {
        self.begin_ticket(doc, page, RenderKind::Thumbnail)
    }

    fn begin_ticket(&self, doc: DocId, page: u32, kind: RenderKind) -> RenderTicket {
        let mut versions = self
            .render_versions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let version = self.next_render_version.fetch_add(1, Ordering::Relaxed);
        versions.insert((doc, page, kind), version);
        RenderTicket {
            doc,
            page,
            kind,
            version,
            versions: self.render_versions.clone(),
        }
    }

    pub async fn render_page_with_ticket(
        &self,
        ticket: RenderTicket,
        scale: f32,
    ) -> Result<Option<Bitmap>, PdfError> {
        let completed_ticket = ticket.clone();
        let (reply, response) = oneshot::channel();
        self.tx
            .send(Command::RenderPage {
                doc: ticket.doc,
                page: ticket.page,
                scale,
                ticket: Some(ticket),
                reply,
            })
            .map_err(|_| PdfError::WorkerStopped)?;
        let result = response.await.map_err(|_| PdfError::WorkerStopped)?;
        completed_ticket.finish();
        result
    }

    pub async fn thumbnail(&self, doc: DocId, page: u32, max_px: u32) -> Result<Bitmap, PdfError> {
        let (reply, response) = oneshot::channel();
        self.tx
            .send(Command::Thumbnail {
                doc,
                page,
                max_px,
                ticket: None,
                reply,
            })
            .map_err(|_| PdfError::WorkerStopped)?;
        response
            .await
            .map_err(|_| PdfError::WorkerStopped)??
            .ok_or(PdfError::RenderCancelled)
    }

    pub async fn thumbnail_with_ticket(
        &self,
        ticket: RenderTicket,
        max_px: u32,
    ) -> Result<Option<Bitmap>, PdfError> {
        let completed_ticket = ticket.clone();
        let (reply, response) = oneshot::channel();
        self.tx
            .send(Command::Thumbnail {
                doc: ticket.doc,
                page: ticket.page,
                max_px,
                ticket: Some(ticket),
                reply,
            })
            .map_err(|_| PdfError::WorkerStopped)?;
        let result = response.await.map_err(|_| PdfError::WorkerStopped)?;
        completed_ticket.finish();
        result
    }

    pub async fn close(&self, doc: DocId) -> Result<(), PdfError> {
        self.queue_close(doc)?
            .await
            .map_err(|_| PdfError::WorkerStopped)
    }

    pub(crate) fn queue_close(&self, doc: DocId) -> Result<oneshot::Receiver<()>, PdfError> {
        if let Ok(mut versions) = self.render_versions.lock() {
            versions.retain(|(version_doc, _, _), _| *version_doc != doc);
        }
        let (reply, response) = oneshot::channel();
        self.tx
            .send(Command::Close { doc, reply })
            .map_err(|_| PdfError::WorkerStopped)?;
        Ok(response)
    }

    pub(crate) async fn edit_with_snapshot(
        &self,
        doc: DocId,
        edit: crate::document_session::Edit,
    ) -> Result<crate::worker::SnapshotResult, PdfError> {
        let (reply, response) = oneshot::channel();
        self.tx
            .send(Command::EditWithSnapshot { doc, edit, reply })
            .map_err(|_| PdfError::WorkerStopped)?;
        response.await.map_err(|_| PdfError::WorkerStopped)?
    }

    pub(crate) async fn restore_snapshot(
        &self,
        doc: DocId,
        bytes: Vec<u8>,
    ) -> Result<crate::worker::SnapshotResult, PdfError> {
        let (reply, response) = oneshot::channel();
        self.tx
            .send(Command::RestoreSnapshot { doc, bytes, reply })
            .map_err(|_| PdfError::WorkerStopped)?;
        response.await.map_err(|_| PdfError::WorkerStopped)?
    }

    pub async fn delete_pages(&self, doc: DocId, pages: Vec<u32>) -> Result<DocMeta, PdfError> {
        let (reply, response) = oneshot::channel();
        self.tx
            .send(Command::DeletePages { doc, pages, reply })
            .map_err(|_| PdfError::WorkerStopped)?;
        response.await.map_err(|_| PdfError::WorkerStopped)?
    }

    pub async fn rotate_pages(
        &self,
        doc: DocId,
        pages: Vec<u32>,
        degrees: i32,
    ) -> Result<DocMeta, PdfError> {
        let (reply, response) = oneshot::channel();
        self.tx
            .send(Command::RotatePages {
                doc,
                pages,
                degrees,
                reply,
            })
            .map_err(|_| PdfError::WorkerStopped)?;
        response.await.map_err(|_| PdfError::WorkerStopped)?
    }

    /// Replaces the document's page sequence with a zero-based permutation.
    pub async fn reorder_pages(
        &self,
        doc: DocId,
        new_order: Vec<u32>,
    ) -> Result<DocMeta, PdfError> {
        let (reply, response) = oneshot::channel();
        self.tx
            .send(Command::ReorderPages {
                doc,
                new_order,
                reply,
            })
            .map_err(|_| PdfError::WorkerStopped)?;
        response.await.map_err(|_| PdfError::WorkerStopped)?
    }

    /// Writes selected zero-based pages, in the requested order, to a new PDF.
    pub async fn extract_pages(
        &self,
        doc: DocId,
        pages: Vec<u32>,
        out: PathBuf,
    ) -> Result<(), PdfError> {
        let (reply, response) = oneshot::channel();
        self.tx
            .send(Command::ExtractPages {
                doc,
                pages,
                out,
                reply,
            })
            .map_err(|_| PdfError::WorkerStopped)?;
        response.await.map_err(|_| PdfError::WorkerStopped)?
    }

    /// Inserts every page from `other` before `insert_at` (zero-based; page_count appends).
    pub async fn merge_from(
        &self,
        doc: DocId,
        other: PathBuf,
        insert_at: u32,
    ) -> Result<DocMeta, PdfError> {
        let (reply, response) = oneshot::channel();
        self.tx
            .send(Command::MergeFrom {
                doc,
                other,
                insert_at,
                reply,
            })
            .map_err(|_| PdfError::WorkerStopped)?;
        response.await.map_err(|_| PdfError::WorkerStopped)?
    }

    /// Saves a document to a path using a same-directory temporary file and replacement.
    pub async fn save(&self, doc: DocId, path: PathBuf) -> Result<(), PdfError> {
        let (reply, response) = oneshot::channel();
        self.tx
            .send(Command::Save { doc, path, reply })
            .map_err(|_| PdfError::WorkerStopped)?;
        response.await.map_err(|_| PdfError::WorkerStopped)?
    }

    pub async fn form_fields(&self, doc: DocId) -> Result<Vec<FormField>, PdfError> {
        let (reply, response) = oneshot::channel();
        self.tx
            .send(Command::FormFields { doc, reply })
            .map_err(|_| PdfError::WorkerStopped)?;
        response.await.map_err(|_| PdfError::WorkerStopped)?
    }

    pub async fn set_field_value(
        &self,
        doc: DocId,
        field: FieldId,
        value: FieldValue,
    ) -> Result<DocMeta, PdfError> {
        let (reply, response) = oneshot::channel();
        self.tx
            .send(Command::SetFieldValue {
                doc,
                field,
                value,
                reply,
            })
            .map_err(|_| PdfError::WorkerStopped)?;
        response.await.map_err(|_| PdfError::WorkerStopped)?
    }

    /// Flattens form widgets and annotations into page contents.
    pub async fn flatten_forms(&self, doc: DocId) -> Result<DocMeta, PdfError> {
        let (reply, response) = oneshot::channel();
        self.tx
            .send(Command::FlattenForms { doc, reply })
            .map_err(|_| PdfError::WorkerStopped)?;
        response.await.map_err(|_| PdfError::WorkerStopped)?
    }

    pub(crate) async fn extract_text_lines(
        &self,
        doc: DocId,
    ) -> Result<Vec<Vec<ExtractedTextLine>>, PdfError> {
        let (reply, response) = oneshot::channel();
        self.tx
            .send(Command::ExtractText { doc, reply })
            .map_err(|_| PdfError::WorkerStopped)?;
        response.await.map_err(|_| PdfError::WorkerStopped)?
    }

    /// Places a PNG or JPEG signature image in visible page coordinates.
    pub async fn place_image(
        &self,
        doc: DocId,
        page: u32,
        image: Vec<u8>,
        rect: UiRect,
    ) -> Result<DocMeta, PdfError> {
        let (reply, response) = oneshot::channel();
        self.tx
            .send(Command::PlaceImage {
                doc,
                page,
                image,
                rect,
                reply,
            })
            .map_err(|_| PdfError::WorkerStopped)?;
        response.await.map_err(|_| PdfError::WorkerStopped)?
    }
}
