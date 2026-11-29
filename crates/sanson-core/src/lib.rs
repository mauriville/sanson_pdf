//! PDF operations for Sanson PDF. This crate intentionally has no UI dependency.

mod engine;
mod error;
pub mod geometry;
mod loader;
mod pages;
mod worker;

pub use engine::{Bitmap, DocId, DocMeta, Engine, PageSize, RenderTicket};
pub use error::PdfError;
pub use pages::parse_page_range;
