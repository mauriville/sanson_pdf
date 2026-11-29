//! Batch-oriented PDF tools that do not depend on the application UI.

mod images;
mod layout;
mod security;
mod split;

pub use images::{ImageFormat, ImagesToPdfOptions, PageFit, images_to_pdf, pdf_to_images};
pub use layout::{
    CropMargins, PageNumberOptions, PageNumberPosition, WatermarkOptions, add_page_numbers,
    add_text_watermark, crop_pdf,
};
pub use security::{ProtectOptions, ProtectPermissions, protect_pdf, unlock_pdf};
pub use split::{SplitMode, split_pdf};
