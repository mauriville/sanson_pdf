use std::{collections::HashMap, path::PathBuf, sync::mpsc, thread};

use crossbeam_channel::{Receiver, Sender, unbounded};
use futures::channel::oneshot;
use pdfium_render::prelude::{
    PdfDocument, PdfPageRenderRotation, PdfRenderConfig, PdfSecurityHandlerRevision, Pdfium,
    PdfiumError, PdfiumInternalError,
};

use crate::{Bitmap, DocId, DocMeta, PageSize, PdfError, RenderTicket, loader::bind_pdfium};

pub(super) enum Command {
    Open {
        path: PathBuf,
        password: Option<String>,
        reply: oneshot::Sender<Result<DocMeta, PdfError>>,
    },
    RenderPage {
        doc: DocId,
        page: u32,
        scale: f32,
        ticket: Option<RenderTicket>,
        reply: oneshot::Sender<Result<Option<Bitmap>, PdfError>>,
    },
    Thumbnail {
        doc: DocId,
        page: u32,
        max_px: u32,
        ticket: Option<RenderTicket>,
        reply: oneshot::Sender<Result<Option<Bitmap>, PdfError>>,
    },
    Close {
        doc: DocId,
        reply: oneshot::Sender<()>,
    },
}

pub(super) fn start_worker() -> Result<Sender<Command>, PdfError> {
    let (tx, rx) = unbounded();
    let (ready_tx, ready_rx) = mpsc::sync_channel(1);

    let worker = thread::Builder::new()
        .name("sanson-pdfium".to_owned())
        .spawn(move || match bind_pdfium() {
            Ok(bindings) => {
                let pdfium = Pdfium::new(bindings);
                if ready_tx.send(Ok(())).is_ok() {
                    run_worker(rx, &pdfium);
                }
            }
            Err(error) => {
                let _ = ready_tx.send(Err(error));
            }
        })
        .map_err(|error| PdfError::WorkerStart(error.to_string()))?;

    match ready_rx.recv() {
        Ok(Ok(())) => {
            drop(worker);
            Ok(tx)
        }
        Ok(Err(error)) => {
            drop(worker);
            Err(PdfError::PdfiumUnavailable(error))
        }
        Err(error) => {
            drop(worker);
            Err(PdfError::WorkerStart(error.to_string()))
        }
    }
}

fn run_worker<'a>(rx: Receiver<Command>, pdfium: &'a Pdfium) {
    let mut documents: HashMap<DocId, PdfDocument<'a>> = HashMap::new();
    let mut next_doc_id = 1_u64;

    while let Ok(command) = rx.recv() {
        match command {
            Command::Open {
                path,
                password,
                reply,
            } => {
                let result =
                    open_document(pdfium, &mut documents, &mut next_doc_id, path, password);
                let _ = reply.send(result);
            }
            Command::RenderPage {
                doc,
                page,
                scale,
                ticket,
                reply,
            } => {
                let result = if ticket.as_ref().is_some_and(|ticket| !ticket.is_current()) {
                    Ok(None)
                } else {
                    render_page(&documents, doc, page, scale, ticket.as_ref())
                };
                let _ = reply.send(result);
            }
            Command::Thumbnail {
                doc,
                page,
                max_px,
                ticket,
                reply,
            } => {
                let result = if ticket.as_ref().is_some_and(|ticket| !ticket.is_current()) {
                    Ok(None)
                } else {
                    render_thumbnail(&documents, doc, page, max_px, ticket.as_ref())
                };
                let _ = reply.send(result);
            }
            Command::Close { doc, reply } => {
                documents.remove(&doc);
                let _ = reply.send(());
            }
        }
    }
}

fn open_document<'a>(
    pdfium: &'a Pdfium,
    documents: &mut HashMap<DocId, PdfDocument<'a>>,
    next_doc_id: &mut DocId,
    path: PathBuf,
    password: Option<String>,
) -> Result<DocMeta, PdfError> {
    let document = pdfium
        .load_pdf_from_file(&path, password.as_deref())
        .map_err(map_open_error)?;

    let page_count = u32::try_from(document.pages().len())
        .map_err(|_| PdfError::Pdfium("page count exceeds the supported range".to_owned()))?;
    let page_sizes = document
        .pages()
        .as_range()
        .map(|index| {
            let page = document
                .pages()
                .get(index)
                .map_err(|error| PdfError::Pdfium(error.to_string()))?;
            let mut width_pt = page.width().value;
            let mut height_pt = page.height().value;
            if matches!(
                page.rotation()
                    .map_err(|error| PdfError::Pdfium(error.to_string()))?,
                PdfPageRenderRotation::Degrees90 | PdfPageRenderRotation::Degrees270
            ) {
                std::mem::swap(&mut width_pt, &mut height_pt);
            }
            Ok(PageSize {
                width_pt,
                height_pt,
            })
        })
        .collect::<Result<Vec<_>, PdfError>>()?;

    let id = *next_doc_id;
    *next_doc_id = next_doc_id.saturating_add(1);
    let encrypted = !matches!(
        document.permissions().security_handler_revision(),
        Ok(PdfSecurityHandlerRevision::Unprotected)
    );
    documents.insert(id, document);

    Ok(DocMeta {
        id,
        page_count,
        page_sizes,
        dirty: false,
        encrypted,
    })
}

fn render_page(
    documents: &HashMap<DocId, PdfDocument<'_>>,
    doc: DocId,
    page_index: u32,
    scale: f32,
    ticket: Option<&RenderTicket>,
) -> Result<Option<Bitmap>, PdfError> {
    if !scale.is_finite() || scale <= 0.0 {
        return Err(PdfError::InvalidScale);
    }

    let document = documents.get(&doc).ok_or(PdfError::UnknownDocument(doc))?;
    let page_count = u32::try_from(document.pages().len()).unwrap_or(0);
    let index = i32::try_from(page_index).map_err(|_| PdfError::PageOutOfBounds {
        page: page_index,
        page_count,
    })?;
    let page = document
        .pages()
        .get(index)
        .map_err(|_| PdfError::PageOutOfBounds {
            page: page_index,
            page_count,
        })?;

    let rotation = page
        .rotation()
        .map_err(|error| PdfError::Pdfium(error.to_string()))?;
    let bitmap = page
        .render_with_config(
            &PdfRenderConfig::new()
                .scale_page_by_factor(scale)
                .rotate(rotation, false)
                .render_form_data(true)
                .set_reverse_byte_order(false),
        )
        .map_err(|error| PdfError::Pdfium(error.to_string()))?;
    if ticket.is_some_and(|ticket| !ticket.is_current()) {
        return Ok(None);
    }

    Ok(Some(bitmap_to_image(bitmap)?))
}

fn render_thumbnail(
    documents: &HashMap<DocId, PdfDocument<'_>>,
    doc: DocId,
    page_index: u32,
    max_px: u32,
    ticket: Option<&RenderTicket>,
) -> Result<Option<Bitmap>, PdfError> {
    if max_px == 0 {
        return Err(PdfError::InvalidThumbnailSize);
    }
    let document = documents.get(&doc).ok_or(PdfError::UnknownDocument(doc))?;
    let page_count = u32::try_from(document.pages().len()).unwrap_or(0);
    let index = i32::try_from(page_index).map_err(|_| PdfError::PageOutOfBounds {
        page: page_index,
        page_count,
    })?;
    let page = document
        .pages()
        .get(index)
        .map_err(|_| PdfError::PageOutOfBounds {
            page: page_index,
            page_count,
        })?;
    let width = page.width().value;
    let height = page.height().value;
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return Err(PdfError::Pdfium("page has invalid dimensions".to_owned()));
    }
    let scale = max_px as f32 / width.max(height);
    let rotation = page
        .rotation()
        .map_err(|error| PdfError::Pdfium(error.to_string()))?;
    let bitmap = page
        .render_with_config(
            &PdfRenderConfig::new()
                .scale_page_by_factor(scale)
                .rotate(rotation, false)
                .render_form_data(true)
                .set_reverse_byte_order(false),
        )
        .map_err(|error| PdfError::Pdfium(error.to_string()))?;
    if ticket.is_some_and(|ticket| !ticket.is_current()) {
        return Ok(None);
    }
    Ok(Some(bitmap_to_image(bitmap)?))
}

fn bitmap_to_image(bitmap: pdfium_render::prelude::PdfBitmap) -> Result<Bitmap, PdfError> {
    let width = u32::try_from(bitmap.width())
        .map_err(|_| PdfError::Pdfium("rendered page width is invalid".to_owned()))?;
    let height = u32::try_from(bitmap.height())
        .map_err(|_| PdfError::Pdfium("rendered page height is invalid".to_owned()))?;
    let pixels = bitmap.as_raw_bytes();

    Ok(Bitmap {
        width,
        height,
        pixels,
    })
}

fn map_open_error(error: PdfiumError) -> PdfError {
    match error {
        PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::PasswordError) => {
            PdfError::PasswordRequired
        }
        error => PdfError::Pdfium(error.to_string()),
    }
}
