//! PDF operations for Sanson PDF. This crate intentionally has no UI dependency.

mod document_session;
mod engine;
mod error;
mod forms;
pub mod geometry;
mod loader;
mod pages;
pub mod session;
mod signature;
pub mod tools;
mod worker;

pub use document_session::{DocumentSession, LayoutEdit, PageEdit, SessionInfo};
pub use engine::{Bitmap, DocId, DocMeta, Engine, PageSize, RenderTicket};
pub use error::PdfError;
pub use forms::{FieldId, FieldValue, FormField, FormFieldKind, FormFieldOption};
pub use pages::parse_page_range;
pub use signature::remove_white_background;
