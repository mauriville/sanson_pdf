use thiserror::Error;

#[derive(Debug, Error)]
pub enum PdfError {
    #[error("PDFium is unavailable: {0}")]
    PdfiumUnavailable(String),
    #[error("PDFium error: {0}")]
    Pdfium(String),
    #[error("the PDF requires a password")]
    PasswordRequired,
    #[error("PDFium worker could not be started: {0}")]
    WorkerStart(String),
    #[error("PDFium worker has stopped")]
    WorkerStopped,
    #[error("a PDF operation panicked; the affected document was closed and should be reopened")]
    WorkerPanicked,
    #[error("document {0} is not open")]
    UnknownDocument(u64),
    #[error("page index {page} is outside the document ({page_count} pages)")]
    PageOutOfBounds { page: u32, page_count: u32 },
    #[error("render scale must be finite and greater than zero")]
    InvalidScale,
    #[error("thumbnail size must be greater than zero")]
    InvalidThumbnailSize,
    #[error("render exceeds the safe pixel or side-length limit")]
    RenderTooLarge,
    #[error("the render request was cancelled")]
    RenderCancelled,
    #[error("page selection is empty")]
    EmptyPageSelection,
    #[error("page {page} appears more than once in the selection")]
    DuplicatePage { page: u32 },
    #[error("cannot delete every page from a document")]
    CannotDeleteAllPages,
    #[error("page order must contain every page exactly once")]
    InvalidPageOrder,
    #[error("rotation must be a non-zero multiple of 90 degrees")]
    InvalidRotation,
    #[error("encrypted PDFs are read-only; open an unlocked copy to edit pages")]
    EncryptedEditing,
    #[error("there is no edit to undo or redo")]
    NoHistory,
    #[error("choose an output file other than the open PDF")]
    OutputIsSource,
    #[error("page insertion index {index} is outside the document ({page_count} pages)")]
    InvalidInsertIndex { index: u32, page_count: u32 },
    #[error("invalid page range: {0}")]
    InvalidPageRange(String),
    #[error("form field was not found")]
    UnknownFormField,
    #[error("form field is read-only")]
    ReadOnlyFormField,
    #[error("the value is not valid for this form field")]
    InvalidFormValue,
    #[error("the image data is invalid or unsupported")]
    InvalidImage,
    #[error("the image placement rectangle is invalid or outside the visible page")]
    InvalidImageRect,
    #[error("PDF tool failed: {0}")]
    Tool(String),
    #[error("file operation failed: {0}")]
    Io(String),
}
