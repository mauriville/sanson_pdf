use std::{
    collections::{HashMap, HashSet},
    fs,
    io::Write as _,
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
};

use crossbeam_channel::{Receiver, Sender, unbounded};
use futures::channel::oneshot;
use pdfium_render::prelude::{
    PdfDocument, PdfPageRenderRotation, PdfRenderConfig, PdfSecurityHandlerRevision, Pdfium,
    PdfiumError, PdfiumInternalError,
};

use crate::{
    Bitmap, DocId, DocMeta, FieldId, FieldValue, FormField, PageEdit, PageSize, PdfError,
    RenderTicket, document_session::Edit, engine::ExtractedTextLine, forms, geometry::UiRect,
    loader::bind_pdfium, signature,
};

pub(crate) type SnapshotResult = (DocMeta, Vec<FormField>, Vec<u8>);

const MAX_RENDER_PIXELS: f64 = 16_000_000.0;
const MAX_RENDER_SIDE: f64 = 12_000.0;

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
    DeletePages {
        doc: DocId,
        pages: Vec<u32>,
        reply: oneshot::Sender<Result<DocMeta, PdfError>>,
    },
    RotatePages {
        doc: DocId,
        pages: Vec<u32>,
        degrees: i32,
        reply: oneshot::Sender<Result<DocMeta, PdfError>>,
    },
    ReorderPages {
        doc: DocId,
        new_order: Vec<u32>,
        reply: oneshot::Sender<Result<DocMeta, PdfError>>,
    },
    ExtractPages {
        doc: DocId,
        pages: Vec<u32>,
        out: PathBuf,
        reply: oneshot::Sender<Result<(), PdfError>>,
    },
    MergeFrom {
        doc: DocId,
        other: PathBuf,
        insert_at: u32,
        reply: oneshot::Sender<Result<DocMeta, PdfError>>,
    },
    Save {
        doc: DocId,
        path: PathBuf,
        reply: oneshot::Sender<Result<(), PdfError>>,
    },
    EditWithSnapshot {
        doc: DocId,
        edit: Edit,
        reply: oneshot::Sender<Result<SnapshotResult, PdfError>>,
    },
    RestoreSnapshot {
        doc: DocId,
        bytes: Vec<u8>,
        reply: oneshot::Sender<Result<SnapshotResult, PdfError>>,
    },
    FormFields {
        doc: DocId,
        reply: oneshot::Sender<Result<Vec<FormField>, PdfError>>,
    },
    SetFieldValue {
        doc: DocId,
        field: FieldId,
        value: FieldValue,
        reply: oneshot::Sender<Result<DocMeta, PdfError>>,
    },
    FlattenForms {
        doc: DocId,
        reply: oneshot::Sender<Result<DocMeta, PdfError>>,
    },
    ExtractText {
        doc: DocId,
        reply: oneshot::Sender<Result<Vec<Vec<ExtractedTextLine>>, PdfError>>,
    },
    PlaceImage {
        doc: DocId,
        page: u32,
        image: Vec<u8>,
        rect: UiRect,
        reply: oneshot::Sender<Result<DocMeta, PdfError>>,
    },
}

pub(super) fn start_worker(library: Option<PathBuf>) -> Result<Sender<Command>, PdfError> {
    let (tx, rx) = unbounded();
    let (ready_tx, ready_rx) = mpsc::sync_channel(1);

    let worker = thread::Builder::new()
        .name("sanson-pdfium".to_owned())
        .spawn(move || match bind_pdfium(library.as_deref()) {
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
                let result = guard_worker(&mut documents, Some(next_doc_id), |documents| {
                    open_document(pdfium, documents, &mut next_doc_id, path, password)
                });
                if let Err(Ok(meta)) = reply.send(result) {
                    documents.remove(&meta.id);
                }
            }
            Command::RenderPage {
                doc,
                page,
                scale,
                ticket,
                reply,
            } => {
                let result = guard_worker(&mut documents, Some(doc), |documents| {
                    if ticket.as_ref().is_some_and(|ticket| !ticket.is_current()) {
                        Ok(None)
                    } else {
                        render_page(documents, doc, page, scale, ticket.as_ref())
                    }
                });
                let _ = reply.send(result);
            }
            Command::Thumbnail {
                doc,
                page,
                max_px,
                ticket,
                reply,
            } => {
                let result = guard_worker(&mut documents, Some(doc), |documents| {
                    if ticket.as_ref().is_some_and(|ticket| !ticket.is_current()) {
                        Ok(None)
                    } else {
                        render_thumbnail(documents, doc, page, max_px, ticket.as_ref())
                    }
                });
                let _ = reply.send(result);
            }
            Command::Close { doc, reply } => {
                documents.remove(&doc);
                let _ = reply.send(());
            }
            Command::DeletePages { doc, pages, reply } => {
                let result = guard_worker(&mut documents, Some(doc), |documents| {
                    delete_pages(documents, doc, pages)
                });
                let _ = reply.send(result);
            }
            Command::RotatePages {
                doc,
                pages,
                degrees,
                reply,
            } => {
                let result = guard_worker(&mut documents, Some(doc), |documents| {
                    rotate_pages(documents, doc, pages, degrees)
                });
                let _ = reply.send(result);
            }
            Command::ReorderPages {
                doc,
                new_order,
                reply,
            } => {
                let result = guard_worker(&mut documents, Some(doc), |documents| {
                    reorder_pages(pdfium, documents, doc, new_order)
                });
                let _ = reply.send(result);
            }
            Command::ExtractPages {
                doc,
                pages,
                out,
                reply,
            } => {
                let result = guard_worker(&mut documents, Some(doc), |documents| {
                    extract_pages(pdfium, documents, doc, pages, out)
                });
                let _ = reply.send(result);
            }
            Command::MergeFrom {
                doc,
                other,
                insert_at,
                reply,
            } => {
                let result = guard_worker(&mut documents, Some(doc), |documents| {
                    merge_from(pdfium, documents, doc, other, insert_at)
                });
                let _ = reply.send(result);
            }
            Command::Save { doc, path, reply } => {
                let result = guard_worker(&mut documents, Some(doc), |documents| {
                    save_document(documents, doc, &path)
                });
                let _ = reply.send(result);
            }
            Command::EditWithSnapshot { doc, edit, reply } => {
                let result = guard_worker(&mut documents, Some(doc), |documents| {
                    edit_with_snapshot(pdfium, documents, doc, edit)
                });
                let _ = reply.send(result);
            }
            Command::RestoreSnapshot { doc, bytes, reply } => {
                let result = guard_worker(&mut documents, Some(doc), |documents| {
                    let previous = snapshot(documents, doc)?;
                    let restored = pdfium
                        .load_pdf_from_byte_vec(bytes, None)
                        .map_err(map_open_error)?;
                    let meta = document_meta(doc, &restored, true)?;
                    let fields = forms::list_form_fields(&restored)?;
                    documents.insert(doc, restored);
                    Ok((meta, fields, previous))
                });
                let _ = reply.send(result);
            }
            Command::FormFields { doc, reply } => {
                let result = guard_worker(&mut documents, Some(doc), |documents| {
                    documents
                        .get(&doc)
                        .ok_or(PdfError::UnknownDocument(doc))
                        .and_then(forms::list_form_fields)
                });
                let _ = reply.send(result);
            }
            Command::SetFieldValue {
                doc,
                field,
                value,
                reply,
            } => {
                let result = guard_worker(&mut documents, Some(doc), |documents| {
                    set_form_value(pdfium, documents, doc, field, value)
                });
                let _ = reply.send(result);
            }
            Command::FlattenForms { doc, reply } => {
                let result = guard_worker(&mut documents, Some(doc), |documents| {
                    flatten_forms(documents, doc)
                });
                let _ = reply.send(result);
            }
            Command::ExtractText { doc, reply } => {
                let result = guard_worker(&mut documents, Some(doc), |documents| {
                    documents
                        .get(&doc)
                        .ok_or(PdfError::UnknownDocument(doc))
                        .and_then(extract_text_lines)
                });
                let _ = reply.send(result);
            }
            Command::PlaceImage {
                doc,
                page,
                image,
                rect,
                reply,
            } => {
                let result = guard_worker(&mut documents, Some(doc), |documents| {
                    documents
                        .get_mut(&doc)
                        .ok_or(PdfError::UnknownDocument(doc))
                        .and_then(|document| {
                            signature::place_image(document, page, &image, rect)
                                .and_then(|()| document_meta(doc, document, true))
                        })
                });
                let _ = reply.send(result);
            }
        }
    }
}

fn guard_worker<'a, T>(
    documents: &mut HashMap<DocId, PdfDocument<'a>>,
    affected_document: Option<DocId>,
    operation: impl FnOnce(&mut HashMap<DocId, PdfDocument<'a>>) -> Result<T, PdfError>,
) -> Result<T, PdfError> {
    match catch_unwind(AssertUnwindSafe(|| operation(documents))) {
        Ok(result) => result,
        Err(_) => {
            if let Some(doc) = affected_document {
                documents.remove(&doc);
            }
            tracing::error!(
                ?affected_document,
                "PDF worker operation panicked; affected document was closed"
            );
            Err(PdfError::WorkerPanicked)
        }
    }
}

fn extract_text_lines(document: &PdfDocument<'_>) -> Result<Vec<Vec<ExtractedTextLine>>, PdfError> {
    let mut pages = Vec::with_capacity(document.pages().len().max(0) as usize);
    for index in document.pages().as_range() {
        let page = document
            .pages()
            .get(index)
            .map_err(|error| PdfError::Pdfium(error.to_string()))?;
        let text = page
            .text()
            .map_err(|error| PdfError::Pdfium(error.to_string()))?;
        let characters = text.chars();
        let mut glyphs = Vec::with_capacity(characters.len());
        for character in characters.iter() {
            let Some(value) = character.unicode_char() else {
                continue;
            };
            if value == '\0' || value == '\r' || value == '\n' {
                continue;
            }
            let bounds = character
                .tight_bounds()
                .or_else(|_| character.loose_bounds())
                .ok();
            let (x, y) = match bounds {
                Some(bounds) => (bounds.left().value, bounds.bottom().value),
                None => match character.origin() {
                    Ok((x, y)) => (x.value, y.value),
                    Err(_) => continue,
                },
            };
            if !x.is_finite() || !y.is_finite() {
                continue;
            }
            let size = character.scaled_font_size().value;
            glyphs.push((
                value,
                x,
                y,
                if size.is_finite() && size > 0.0 {
                    size
                } else {
                    0.0
                },
            ));
        }
        glyphs.sort_by(|left, right| {
            right
                .2
                .total_cmp(&left.2)
                .then_with(|| left.1.total_cmp(&right.1))
        });

        let mut lines: Vec<ExtractedTextLine> = Vec::new();
        let mut line_glyphs: Vec<(char, f32, f32)> = Vec::new();
        let mut line_y = 0.0;
        for (value, x, y, size) in glyphs {
            let tolerance = (size * 0.45).max(1.5);
            let same_line = !line_glyphs.is_empty() && (line_y - y).abs() <= tolerance;
            if !same_line && !line_glyphs.is_empty() {
                finish_text_line(&mut lines, &mut line_glyphs, line_y);
            }
            if line_glyphs.is_empty() {
                line_y = y;
            } else {
                let count = line_glyphs.len() as f32;
                line_y = (line_y * count + y) / (count + 1.0);
            }
            line_glyphs.push((value, x, size));
        }
        if !line_glyphs.is_empty() {
            finish_text_line(&mut lines, &mut line_glyphs, line_y);
        }
        if lines.is_empty() {
            for fallback_line in text
                .all()
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
            {
                lines.push(ExtractedTextLine {
                    text: fallback_line.to_owned(),
                    font_size: 0.0,
                    baseline_y: 0.0,
                });
            }
        }
        pages.push(lines);
    }
    Ok(pages)
}

fn finish_text_line(
    lines: &mut Vec<ExtractedTextLine>,
    glyphs: &mut Vec<(char, f32, f32)>,
    baseline_y: f32,
) {
    glyphs.sort_by(|left, right| left.1.total_cmp(&right.1));
    let count = glyphs.len() as f32;
    let font_size = glyphs.iter().map(|(_, _, size)| *size).sum::<f32>() / count;
    let text: String = glyphs
        .drain(..)
        .map(|(character, _, _)| character)
        .collect();
    let text = text.trim().to_owned();
    if !text.is_empty() {
        lines.push(ExtractedTextLine {
            text,
            font_size,
            baseline_y,
        });
    }
}

fn open_document<'a>(
    pdfium: &'a Pdfium,
    documents: &mut HashMap<DocId, PdfDocument<'a>>,
    next_doc_id: &mut DocId,
    path: PathBuf,
    password: Option<String>,
) -> Result<DocMeta, PdfError> {
    let bytes = fs::read(&path).map_err(|error| PdfError::Io(error.to_string()))?;
    let document = pdfium
        .load_pdf_from_byte_vec(bytes, password.as_deref())
        .map_err(map_open_error)?;

    let id = *next_doc_id;
    *next_doc_id = next_doc_id.saturating_add(1);
    let meta = document_meta(id, &document, false)?;
    documents.insert(id, document);

    Ok(meta)
}

fn document_meta(id: DocId, document: &PdfDocument<'_>, dirty: bool) -> Result<DocMeta, PdfError> {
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
            let width_pt = page.width().value;
            let height_pt = page.height().value;
            Ok(PageSize {
                width_pt,
                height_pt,
            })
        })
        .collect::<Result<Vec<_>, PdfError>>()?;
    let encrypted = !matches!(
        document.permissions().security_handler_revision(),
        Ok(PdfSecurityHandlerRevision::Unprotected)
    );

    Ok(DocMeta {
        id,
        page_count,
        page_sizes,
        dirty,
        encrypted,
    })
}

fn validate_page_selection(pages: &[u32], page_count: u32) -> Result<Vec<i32>, PdfError> {
    if pages.is_empty() {
        return Err(PdfError::EmptyPageSelection);
    }
    let mut seen = HashSet::with_capacity(pages.len());
    pages
        .iter()
        .map(|&page| {
            if page >= page_count {
                return Err(PdfError::PageOutOfBounds { page, page_count });
            }
            if !seen.insert(page) {
                return Err(PdfError::DuplicatePage { page: page + 1 });
            }
            i32::try_from(page).map_err(|_| PdfError::PageOutOfBounds { page, page_count })
        })
        .collect()
}

fn delete_pages(
    documents: &mut HashMap<DocId, PdfDocument<'_>>,
    doc: DocId,
    pages: Vec<u32>,
) -> Result<DocMeta, PdfError> {
    let document = documents
        .get_mut(&doc)
        .ok_or(PdfError::UnknownDocument(doc))?;
    let page_count = u32::try_from(document.pages().len())
        .map_err(|_| PdfError::Pdfium("page count exceeds the supported range".to_owned()))?;
    let mut indices = validate_page_selection(&pages, page_count)?;
    if indices.len() == page_count as usize {
        return Err(PdfError::CannotDeleteAllPages);
    }
    indices.sort_unstable_by(|left, right| right.cmp(left));
    for index in indices {
        document
            .pages_mut()
            .get(index)
            .map_err(|error| PdfError::Pdfium(error.to_string()))?
            .delete()
            .map_err(|error| PdfError::Pdfium(error.to_string()))?;
    }
    document_meta(doc, document, true)
}

fn rotate_pages(
    documents: &mut HashMap<DocId, PdfDocument<'_>>,
    doc: DocId,
    pages: Vec<u32>,
    degrees: i32,
) -> Result<DocMeta, PdfError> {
    if degrees == 0 || degrees % 90 != 0 {
        return Err(PdfError::InvalidRotation);
    }
    let document = documents
        .get_mut(&doc)
        .ok_or(PdfError::UnknownDocument(doc))?;
    let page_count = u32::try_from(document.pages().len())
        .map_err(|_| PdfError::Pdfium("page count exceeds the supported range".to_owned()))?;
    let indices = validate_page_selection(&pages, page_count)?;
    for index in indices {
        let mut page = document
            .pages_mut()
            .get(index)
            .map_err(|error| PdfError::Pdfium(error.to_string()))?;
        let rotation = (page
            .rotation()
            .map_err(|error| PdfError::Pdfium(error.to_string()))?
            .as_degrees() as i32
            + degrees.rem_euclid(360))
        .rem_euclid(360);
        let rotation = match rotation {
            0 => PdfPageRenderRotation::None,
            90 => PdfPageRenderRotation::Degrees90,
            180 => PdfPageRenderRotation::Degrees180,
            270 => PdfPageRenderRotation::Degrees270,
            _ => return Err(PdfError::InvalidRotation),
        };
        page.set_rotation(rotation);
    }
    document_meta(doc, document, true)
}

fn reorder_pages<'a>(
    pdfium: &'a Pdfium,
    documents: &mut HashMap<DocId, PdfDocument<'a>>,
    doc: DocId,
    new_order: Vec<u32>,
) -> Result<DocMeta, PdfError> {
    let source = documents.get(&doc).ok_or(PdfError::UnknownDocument(doc))?;
    let page_count = u32::try_from(source.pages().len())
        .map_err(|_| PdfError::Pdfium("page count exceeds the supported range".to_owned()))?;
    let indices = validate_page_selection(&new_order, page_count)?;
    if indices.len() != page_count as usize {
        return Err(PdfError::InvalidPageOrder);
    }

    let mut replacement = pdfium
        .create_new_pdf()
        .map_err(|error| PdfError::Pdfium(error.to_string()))?;
    for (destination, source_index) in indices.into_iter().enumerate() {
        let destination = i32::try_from(destination).map_err(|_| PdfError::InvalidPageOrder)?;
        replacement
            .pages_mut()
            .copy_page_from_document(source, source_index, destination)
            .map_err(|error| PdfError::Pdfium(error.to_string()))?;
    }
    let meta = document_meta(doc, &replacement, true)?;
    documents.insert(doc, replacement);
    Ok(meta)
}

fn extract_pages(
    pdfium: &Pdfium,
    documents: &HashMap<DocId, PdfDocument<'_>>,
    doc: DocId,
    pages: Vec<u32>,
    out: PathBuf,
) -> Result<(), PdfError> {
    let source = documents.get(&doc).ok_or(PdfError::UnknownDocument(doc))?;
    let page_count = u32::try_from(source.pages().len())
        .map_err(|_| PdfError::Pdfium("page count exceeds the supported range".to_owned()))?;
    let indices = validate_page_selection(&pages, page_count)?;
    let mut extracted = pdfium
        .create_new_pdf()
        .map_err(|error| PdfError::Pdfium(error.to_string()))?;
    for (destination, source_index) in indices.into_iter().enumerate() {
        let destination = i32::try_from(destination).map_err(|_| PdfError::InvalidPageOrder)?;
        extracted
            .pages_mut()
            .copy_page_from_document(source, source_index, destination)
            .map_err(|error| PdfError::Pdfium(error.to_string()))?;
    }
    save_bytes_atomically(&out, &extracted.save_to_bytes().map_err(map_pdfium_error)?)
}

fn merge_from(
    pdfium: &Pdfium,
    documents: &mut HashMap<DocId, PdfDocument<'_>>,
    doc: DocId,
    other: PathBuf,
    insert_at: u32,
) -> Result<DocMeta, PdfError> {
    let other_bytes = fs::read(other).map_err(|error| PdfError::Io(error.to_string()))?;
    let other_document = pdfium
        .load_pdf_from_byte_vec(other_bytes, None)
        .map_err(map_open_error)?;
    let other_page_count = other_document.pages().len();
    if other_page_count <= 0 {
        return Err(PdfError::EmptyPageSelection);
    }

    let destination = documents
        .get_mut(&doc)
        .ok_or(PdfError::UnknownDocument(doc))?;
    let page_count = u32::try_from(destination.pages().len())
        .map_err(|_| PdfError::Pdfium("page count exceeds the supported range".to_owned()))?;
    if insert_at > page_count {
        return Err(PdfError::InvalidInsertIndex {
            index: insert_at,
            page_count,
        });
    }
    let destination_index = i32::try_from(insert_at).map_err(|_| PdfError::InvalidInsertIndex {
        index: insert_at,
        page_count,
    })?;
    destination
        .pages_mut()
        .copy_page_range_from_document(
            &other_document,
            0..=(other_page_count - 1),
            destination_index,
        )
        .map_err(map_pdfium_error)?;
    document_meta(doc, destination, true)
}

fn save_document(
    documents: &HashMap<DocId, PdfDocument<'_>>,
    doc: DocId,
    path: &Path,
) -> Result<(), PdfError> {
    save_bytes_atomically(path, &snapshot(documents, doc)?)
}

fn snapshot(documents: &HashMap<DocId, PdfDocument<'_>>, doc: DocId) -> Result<Vec<u8>, PdfError> {
    documents
        .get(&doc)
        .ok_or(PdfError::UnknownDocument(doc))?
        .save_to_bytes()
        .map_err(map_pdfium_error)
}

fn edit_with_snapshot<'a>(
    pdfium: &'a Pdfium,
    documents: &mut HashMap<DocId, PdfDocument<'a>>,
    doc: DocId,
    edit: Edit,
) -> Result<SnapshotResult, PdfError> {
    let previous = snapshot(documents, doc)?;
    if let Edit::Layout(edit) = edit {
        let dir = tempfile::tempdir().map_err(|error| PdfError::Io(error.to_string()))?;
        let input = dir.path().join("input.pdf");
        let output = dir.path().join("output.pdf");
        fs::write(&input, &previous).map_err(|error| PdfError::Io(error.to_string()))?;
        edit.export(&input, &output)?;
        let bytes = fs::read(output).map_err(|error| PdfError::Io(error.to_string()))?;
        let replacement = pdfium
            .load_pdf_from_byte_vec(bytes, None)
            .map_err(map_open_error)?;
        let meta = document_meta(doc, &replacement, true)?;
        let fields = forms::list_form_fields(&replacement)?;
        documents.insert(doc, replacement);
        return Ok((meta, fields, previous));
    }
    if let Edit::Pages(PageEdit::Reorder { order }) = edit {
        let bytes = reorder_snapshot(&previous, &order)?;
        let replacement = pdfium
            .load_pdf_from_byte_vec(bytes, None)
            .map_err(map_open_error)?;
        let meta = document_meta(doc, &replacement, true)?;
        let fields = forms::list_form_fields(&replacement)?;
        documents.insert(doc, replacement);
        return Ok((meta, fields, previous));
    }
    let working = pdfium
        .load_pdf_from_byte_vec(previous.clone(), None)
        .map_err(map_open_error)?;
    let original = documents
        .insert(doc, working)
        .ok_or(PdfError::UnknownDocument(doc))?;
    // Keep the original alive until the edit and its metadata are both valid.
    let result = match edit {
        Edit::Layout(_) => unreachable!("layout handled before staging"),
        Edit::Pages(PageEdit::Delete { pages }) => delete_pages(documents, doc, pages),
        Edit::Pages(PageEdit::Rotate { pages, degrees }) => {
            rotate_pages(documents, doc, pages, degrees)
        }
        Edit::Pages(PageEdit::Reorder { .. }) => {
            unreachable!("reordering was handled before staging")
        }
        Edit::Pages(PageEdit::Merge { other, insert_at }) => {
            merge_from(pdfium, documents, doc, other, insert_at)
        }
        Edit::Field(field, value) => set_form_value(pdfium, documents, doc, field, value),
        Edit::Flatten => flatten_forms(documents, doc),
        Edit::Signature(page, png, bounds) => {
            let document = documents.get_mut(&doc).expect("staged document");
            signature::place_image(document, page, &png, bounds)
                .and_then(|()| document_meta(doc, document, true))
        }
    }
    .and_then(|meta| {
        let fields = forms::list_form_fields(&documents[&doc])?;
        Ok((meta, fields, previous))
    });
    match result {
        Ok(result) => Ok(result),
        Err(error) => {
            documents.insert(doc, original);
            Err(error)
        }
    }
}

fn set_form_value<'a>(
    pdfium: &'a Pdfium,
    documents: &mut HashMap<DocId, PdfDocument<'a>>,
    doc: DocId,
    field: FieldId,
    value: FieldValue,
) -> Result<DocMeta, PdfError> {
    let document = documents
        .get_mut(&doc)
        .ok_or(PdfError::UnknownDocument(doc))?;
    let replacement = match value {
        FieldValue::Selected(index) => {
            Some(forms::set_choice_value(pdfium, document, field, index)?)
        }
        FieldValue::Checked(true)
            if forms::field_kind(document, field)? == crate::FormFieldKind::RadioButton =>
        {
            Some(forms::set_radio_value(pdfium, document, field)?)
        }
        value => {
            forms::set_field_value(document, field, value)?;
            None
        }
    };
    if let Some(replacement) = replacement {
        let meta = document_meta(doc, &replacement, true)?;
        *document = replacement;
        Ok(meta)
    } else {
        document_meta(doc, document, true)
    }
}

fn flatten_forms(
    documents: &mut HashMap<DocId, PdfDocument<'_>>,
    doc: DocId,
) -> Result<DocMeta, PdfError> {
    let document = documents
        .get_mut(&doc)
        .ok_or(PdfError::UnknownDocument(doc))?;
    forms::flatten_form_fields(document)?;
    document_meta(doc, document, true)
}

/// Preserve page object identities and the catalog when rearranging the page tree.
fn reorder_snapshot(bytes: &[u8], order: &[u32]) -> Result<Vec<u8>, PdfError> {
    use lopdf::{Document, Object};

    let pdf_error = |error: lopdf::Error| PdfError::Pdfium(error.to_string());
    let mut pdf = Document::load_mem(bytes).map_err(pdf_error)?;
    let pages: Vec<_> = pdf.get_pages().into_values().collect();
    let count = u32::try_from(pages.len()).map_err(|_| PdfError::InvalidPageOrder)?;
    let indices = validate_page_selection(order, count)?;
    if indices.len() != pages.len() {
        return Err(PdfError::InvalidPageOrder);
    }
    let root = pdf
        .catalog()
        .and_then(|catalog| catalog.get(b"Pages"))
        .and_then(Object::as_reference)
        .map_err(pdf_error)?;
    for &page in &pages {
        // A page moved out of its original branch must keep inherited attributes.
        let page_dictionary = pdf.get_dictionary(page).map_err(pdf_error)?;
        let mut inherited = lopdf::Dictionary::new();
        let mut ancestor = page_dictionary;
        let mut visited = HashSet::new();
        while let Ok(parent) = ancestor.get(b"Parent").and_then(Object::as_reference) {
            if !visited.insert(parent) {
                return Err(PdfError::Pdfium(
                    "the PDF page tree contains a cycle".to_owned(),
                ));
            }
            ancestor = pdf.get_dictionary(parent).map_err(pdf_error)?;
            for key in [b"Resources".as_slice(), b"MediaBox", b"CropBox", b"Rotate"] {
                if !page_dictionary.has(key)
                    && !inherited.has(key)
                    && let Ok(value) = ancestor.get(key)
                {
                    inherited.set(key, value.clone());
                }
            }
        }
        let page = pdf.get_dictionary_mut(page).map_err(pdf_error)?;
        for (key, value) in inherited {
            page.set(key, value);
        }
        page.set("Parent", Object::Reference(root));
    }
    let kids = indices
        .into_iter()
        .map(|index| Object::Reference(pages[index as usize]))
        .collect::<Vec<_>>();
    let root = pdf.get_dictionary_mut(root).map_err(pdf_error)?;
    root.set("Kids", Object::Array(kids));
    root.set("Count", i64::from(count));
    let mut output = Vec::new();
    pdf.save_to(&mut output)
        .map_err(|error| PdfError::Io(error.to_string()))?;
    Ok(output)
}

fn save_bytes_atomically(path: &Path, bytes: &[u8]) -> Result<(), PdfError> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut temporary =
        tempfile::NamedTempFile::new_in(parent).map_err(|error| PdfError::Io(error.to_string()))?;
    temporary
        .write_all(bytes)
        .map_err(|error| PdfError::Io(error.to_string()))?;
    temporary
        .as_file()
        .sync_all()
        .map_err(|error| PdfError::Io(error.to_string()))?;
    temporary
        .persist(path)
        .map_err(|error| PdfError::Io(error.error.to_string()))?;
    Ok(())
}

fn map_pdfium_error(error: PdfiumError) -> PdfError {
    PdfError::Pdfium(error.to_string())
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
    validate_render_size(page.width().value, page.height().value, scale)?;

    let bitmap = page
        .render_with_config(
            &PdfRenderConfig::new()
                .scale_page_by_factor(scale)
                // PDFium already applies the page's intrinsic /Rotate.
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
    validate_render_size(width, height, scale)?;
    let bitmap = page
        .render_with_config(
            &PdfRenderConfig::new()
                .scale_page_by_factor(scale)
                .render_form_data(true)
                .set_reverse_byte_order(false),
        )
        .map_err(|error| PdfError::Pdfium(error.to_string()))?;
    if ticket.is_some_and(|ticket| !ticket.is_current()) {
        return Ok(None);
    }
    Ok(Some(bitmap_to_image(bitmap)?))
}

pub(crate) fn validate_render_size(
    width_pt: f32,
    height_pt: f32,
    scale: f32,
) -> Result<(), PdfError> {
    if !scale.is_finite() || scale <= 0.0 {
        return Err(PdfError::InvalidScale);
    }
    if !width_pt.is_finite() || !height_pt.is_finite() || width_pt <= 0.0 || height_pt <= 0.0 {
        return Err(PdfError::Pdfium("page has invalid dimensions".to_owned()));
    }

    // PDFium rounds the scaled page dimensions to integer pixels. Use ceil here
    // so the allocation limit remains safe regardless of its rounding policy.
    let width_px = (f64::from(width_pt) * f64::from(scale)).ceil().max(1.0);
    let height_px = (f64::from(height_pt) * f64::from(scale)).ceil().max(1.0);
    if width_px > MAX_RENDER_SIDE
        || height_px > MAX_RENDER_SIDE
        || width_px * height_px > MAX_RENDER_PIXELS
    {
        return Err(PdfError::RenderTooLarge);
    }
    Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worker_operation_panics_become_document_errors_without_poisoning_future_calls() {
        let mut documents = HashMap::new();
        let panicked = guard_worker(&mut documents, None, |_| -> Result<(), PdfError> {
            panic!("injected worker panic");
        });
        assert!(matches!(panicked, Err(PdfError::WorkerPanicked)));

        let recovered = guard_worker(&mut documents, None, |_| Ok(()));
        assert!(recovered.is_ok());
    }

    #[test]
    fn render_limit_allows_standard_print_resolution_and_rejects_extreme_sizes() {
        validate_render_size(612.0, 792.0, 300.0 / 72.0)
            .expect("a standard letter page at 300 DPI should render");
        assert!(matches!(
            validate_render_size(612.0, 792.0, 1200.0 / 72.0),
            Err(PdfError::RenderTooLarge)
        ));
    }
}
