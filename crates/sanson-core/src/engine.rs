use std::path::PathBuf;

use crossbeam_channel::Sender;
use futures::channel::oneshot;

use crate::{PdfError, worker::Command};

pub type DocId = u64;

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

#[derive(Clone)]
pub struct Engine {
    tx: Sender<Command>,
}

impl Engine {
    /// Starts a single PDFium worker. PDFium and every document remain on that thread.
    pub fn start() -> Result<Self, PdfError> {
        Ok(Self {
            tx: crate::worker::start_worker()?,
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
                reply,
            })
            .map_err(|_| PdfError::WorkerStopped)?;
        response.await.map_err(|_| PdfError::WorkerStopped)?
    }

    pub async fn close(&self, doc: DocId) -> Result<(), PdfError> {
        let (reply, response) = oneshot::channel();
        self.tx
            .send(Command::Close { doc, reply })
            .map_err(|_| PdfError::WorkerStopped)?;
        response.await.map_err(|_| PdfError::WorkerStopped)
    }
}
