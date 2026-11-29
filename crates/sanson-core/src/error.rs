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
    #[error("document {0} is not open")]
    UnknownDocument(u64),
    #[error("page index {page} is outside the document ({page_count} pages)")]
    PageOutOfBounds { page: u32, page_count: u32 },
    #[error("render scale must be finite and greater than zero")]
    InvalidScale,
    #[error("thumbnail size must be greater than zero")]
    InvalidThumbnailSize,
    #[error("the render request was cancelled")]
    RenderCancelled,
}
