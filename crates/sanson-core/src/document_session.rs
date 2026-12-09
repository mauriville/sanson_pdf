use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
};

use futures::executor::block_on;

use crate::{DocMeta, Engine, FieldId, FieldValue, FormField, PdfError};

const MAX_STEPS: usize = 20;
const MAX_BYTES: usize = 200 * 1024 * 1024;

pub enum PageEdit {
    Delete { pages: Vec<u32> },
    Rotate { pages: Vec<u32>, degrees: i32 },
    Reorder { order: Vec<u32> },
    Merge { other: PathBuf, insert_at: u32 },
}

impl PageEdit {
    fn label(&self) -> &'static str {
        match self {
            Self::Delete { .. } => "Delete Pages",
            Self::Rotate { .. } => "Rotate Pages",
            Self::Reorder { .. } => "Reorder Pages",
            Self::Merge { .. } => "Insert PDF",
        }
    }
}

pub(crate) enum Edit {
    Layout(LayoutEdit),
    Pages(PageEdit),
    Field(FieldId, FieldValue),
    Flatten,
    Signature(u32, Vec<u8>, crate::geometry::UiRect),
}

pub enum LayoutEdit {
    Numbers(crate::tools::PageNumberOptions, u32),
    Watermark(crate::tools::WatermarkOptions),
    Crop(crate::tools::CropMargins, Option<u32>),
}

impl LayoutEdit {
    pub fn export(&self, input: &Path, output: &Path) -> Result<(), PdfError> {
        use crate::tools;
        match self {
            Self::Numbers(options, start) => {
                tools::add_page_numbers_from(input, output, options, *start)
            }
            Self::Watermark(options) => tools::add_text_watermark(input, output, options),
            Self::Crop(margins, page) => tools::crop_pdf_page(input, output, *margins, *page),
        }
    }
}
pub struct SessionInfo {
    pub document: DocMeta,
    /// Monotonically increases whenever the rendered document contents change.
    pub revision: u64,
    pub page_revision: u64,
    pub undo_label: Option<&'static str>,
    pub redo_label: Option<&'static str>,
    pub fields: Vec<FormField>,
}

struct Snapshot {
    bytes: Vec<u8>,
    content: u64,
    page_content: u64,
    label: &'static str,
}

#[derive(Default)]
struct History {
    undo: VecDeque<Snapshot>,
    redo: VecDeque<Snapshot>,
}

impl History {
    fn trim(&mut self, max_bytes: usize) {
        while self.undo.len() + self.redo.len() > MAX_STEPS
            || self
                .undo
                .iter()
                .chain(&self.redo)
                .map(|entry| entry.bytes.capacity())
                .sum::<usize>()
                > max_bytes
        {
            if self.undo.pop_front().is_none() {
                self.redo.pop_front();
            }
        }
    }
}

struct State {
    meta: DocMeta,
    source: PathBuf,
    history: History,
    revision: u64,
    page_revision: u64,
    content: u64,
    page_content: u64,
    saved_content: u64,
    fields: Vec<FormField>,
    last_field: Option<FieldId>,
}

impl State {
    fn info(&self) -> SessionInfo {
        let mut document = self.meta.clone();
        document.dirty = self.content != self.saved_content;
        SessionInfo {
            document,
            revision: self.revision,
            page_revision: self.page_revision,
            undo_label: self.history.undo.back().map(|entry| entry.label),
            redo_label: self.history.redo.back().map(|entry| entry.label),
            fields: self.fields.clone(),
        }
    }

    fn ensure_editable(&self) -> Result<(), PdfError> {
        if self.meta.encrypted {
            return Err(PdfError::EncryptedEditing);
        }
        Ok(())
    }
}

/// Owns one open document. Commands that modify or save it are serialized.
/// Blocking methods should be called outside the UI thread when practical.
pub struct DocumentSession {
    engine: Engine,
    id: u64,
    state: Mutex<State>,
}

impl DocumentSession {
    pub fn apply_layout(&self, edit: LayoutEdit) -> Result<SessionInfo, PdfError> {
        let label = match edit {
            LayoutEdit::Numbers(..) => "Add Page Numbers",
            LayoutEdit::Watermark(_) => "Add Watermark",
            LayoutEdit::Crop(..) => "Crop Pages",
        };
        self.edit(Edit::Layout(edit), label, None)
    }

    pub async fn open(
        engine: Engine,
        source: PathBuf,
        password: Option<String>,
    ) -> Result<Self, PdfError> {
        let meta = engine.open(source.clone(), password).await?;
        let session = Self {
            engine,
            id: meta.id,
            state: Mutex::new(State {
                meta,
                source,
                history: History::default(),
                revision: 0,
                page_revision: 0,
                content: 0,
                page_content: 0,
                saved_content: 0,
                fields: Vec::new(),
                last_field: None,
            }),
        };
        let fields = session.engine.form_fields(session.id).await?;
        session.state().fields = fields;
        Ok(session)
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn info(&self) -> SessionInfo {
        self.state().info()
    }

    pub fn apply(&self, edit: PageEdit) -> Result<SessionInfo, PdfError> {
        let label = edit.label();
        self.edit(Edit::Pages(edit), label, None)
    }

    pub fn set_field(&self, field: FieldId, value: FieldValue) -> Result<SessionInfo, PdfError> {
        self.edit(Edit::Field(field, value), "Edit Form Field", Some(field))
    }

    pub fn flatten_forms(&self) -> Result<SessionInfo, PdfError> {
        self.edit(Edit::Flatten, "Flatten Form", None)
    }

    pub fn place_signature(
        &self,
        page: u32,
        png: Vec<u8>,
        bounds: crate::geometry::UiRect,
    ) -> Result<SessionInfo, PdfError> {
        self.edit(Edit::Signature(page, png, bounds), "Place Signature", None)
    }

    fn edit(
        &self,
        edit: Edit,
        label: &'static str,
        field: Option<FieldId>,
    ) -> Result<SessionInfo, PdfError> {
        let mut state = self.state();
        state.ensure_editable()?;
        let edits_pages = matches!(edit, Edit::Pages(_) | Edit::Signature(..) | Edit::Layout(_));
        let (meta, fields, bytes) = block_on(self.engine.edit_with_snapshot(self.id, edit))?;
        let coalesce = field.is_some() && field == state.last_field;
        let content = state.content;
        state.history.redo.clear();
        if !coalesce {
            let page_content = state.page_content;
            state.history.undo.push_back(Snapshot {
                bytes,
                content,
                page_content,
                label,
            });
        }
        state.history.trim(MAX_BYTES);
        state.last_field = field.filter(|_| !state.history.undo.is_empty());
        state.revision += 1;
        state.content = state.revision;
        if edits_pages {
            state.page_content = state.revision;
            state.page_revision = state.revision;
        }
        state.meta = meta;
        state.fields = fields;
        Ok(state.info())
    }

    pub fn undo(&self) -> Result<SessionInfo, PdfError> {
        self.restore(false)
    }

    pub fn redo(&self) -> Result<SessionInfo, PdfError> {
        self.restore(true)
    }

    fn restore(&self, redo: bool) -> Result<SessionInfo, PdfError> {
        let mut state = self.state();
        let snapshot = if redo {
            state.history.redo.back()
        } else {
            state.history.undo.back()
        };
        let snapshot = snapshot.ok_or(PdfError::NoHistory)?;
        let (meta, fields, bytes) = block_on(
            self.engine
                .restore_snapshot(self.id, snapshot.bytes.clone()),
        )?;
        let reverse = Snapshot {
            bytes,
            content: state.content,
            page_content: state.page_content,
            label: snapshot.label,
        };
        let page_content = snapshot.page_content;
        state.content = snapshot.content;
        if state.page_content != page_content {
            state.page_content = page_content;
            state.page_revision = state.revision + 1;
        }
        if redo {
            state.history.redo.pop_back();
            state.history.undo.push_back(reverse);
        } else {
            state.history.undo.pop_back();
            state.history.redo.push_back(reverse);
        }
        state.history.trim(MAX_BYTES);
        state.revision += 1;
        state.meta = meta;
        state.fields = fields;
        state.last_field = None;
        Ok(state.info())
    }

    pub fn extract(&self, pages: Vec<u32>, output: PathBuf) -> Result<(), PdfError> {
        let state = self.state();
        state.ensure_editable()?;
        if same_file(&state.source, &output) {
            return Err(PdfError::OutputIsSource);
        }
        block_on(self.engine.extract_pages(self.id, pages, output))
    }

    pub fn save(&self, path: PathBuf) -> Result<SessionInfo, PdfError> {
        let mut state = self.state();
        state.ensure_editable()?;
        let destination = save_destination(&path);
        block_on(self.engine.save(self.id, destination.clone()))?;
        state.saved_content = state.content;
        state.last_field = None;
        state.source = destination;
        Ok(state.info())
    }

    /// Writes the current content and returns its identity. The caller can mark it
    /// saved after its own safe-save finishes replacing the original.
    pub fn write_copy(&self, path: PathBuf) -> Result<u64, PdfError> {
        let state = self.state();
        state.ensure_editable()?;
        block_on(self.engine.save(self.id, path))?;
        Ok(state.content)
    }

    pub fn mark_saved(&self, content: u64, path: PathBuf) {
        let mut state = self.state();
        state.saved_content = content;
        state.last_field = None;
        state.source = path;
    }
}

impl Drop for DocumentSession {
    fn drop(&mut self) {
        let _ = self.engine.queue_close(self.id);
    }
}

fn same_file(left: &Path, right: &Path) -> bool {
    left == right
        || left
            .canonicalize()
            .ok()
            .zip(right.canonicalize().ok())
            .is_some_and(|(left, right)| left == right)
}

fn save_destination(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_stays_within_both_limits() {
        let mut history = History::default();
        for content in 0..25 {
            history.undo.push_back(Snapshot {
                bytes: vec![0],
                content,
                page_content: content,
                label: "Edit",
            });
        }
        history.trim(MAX_BYTES);
        assert_eq!(history.undo.len(), MAX_STEPS);
        assert_eq!(history.undo.front().unwrap().content, 5);
        history.undo.push_back(Snapshot {
            bytes: vec![0; 33],
            content: 25,
            page_content: 25,
            label: "Large edit",
        });
        history.trim(32);
        assert!(history.undo.is_empty());
    }
}
