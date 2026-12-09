//! Batch-oriented PDF tools that do not depend on the application UI.

mod images;
mod layout;
mod repair;
mod security;
mod split;
mod text;

pub use images::{
    ImageFormat, ImagesToPdfOptions, PageFit, images_to_pdf, pdf_to_images,
    pdf_to_images_from_document,
};
pub use layout::{
    CropMargins, PageNumberOptions, PageNumberPosition, WatermarkOptions, add_page_numbers,
    add_page_numbers_from, add_text_watermark, crop_pdf, crop_pdf_page,
};
pub use repair::{RepairMethod, RepairReport, repair_pdf};
pub use security::{ProtectOptions, ProtectPermissions, protect_pdf, unlock_pdf};
pub use split::{SplitMode, split_pdf, split_pdf_ranges};
pub use text::{TextFormat, extract_text, extract_text_from_document};
