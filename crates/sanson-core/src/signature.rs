use std::io::Cursor;

use image::{DynamicImage, ImageFormat};
use pdfium_render::prelude::{PdfPageObjectsCommon, PdfPoints};

use crate::{
    PdfError,
    geometry::{PdfRect, UiRect, ui_to_pdf_rect},
};

pub(crate) fn place_image(
    document: &mut pdfium_render::prelude::PdfDocument<'_>,
    page_index: u32,
    image_bytes: &[u8],
    rect: UiRect,
) -> Result<(), PdfError> {
    let image = image::load_from_memory(image_bytes).map_err(|_| PdfError::InvalidImage)?;
    if image.width() == 0 || image.height() == 0 {
        return Err(PdfError::InvalidImage);
    }
    let index = i32::try_from(page_index).map_err(|_| PdfError::PageOutOfBounds {
        page: page_index,
        page_count: document.pages().len().max(0) as u32,
    })?;
    let page_count = u32::try_from(document.pages().len()).unwrap_or(0);
    if page_index >= page_count {
        return Err(PdfError::PageOutOfBounds {
            page: page_index,
            page_count,
        });
    }
    let mut page = document
        .pages_mut()
        .get(index)
        .map_err(|error| PdfError::Pdfium(format!("loading signature page: {error}")))?;
    let boundaries = page.boundaries();
    let crop_box = boundaries
        .crop()
        .or_else(|_| boundaries.media())
        .map_err(|error| PdfError::Pdfium(format!("reading visible page box: {error}")))?
        .bounds;
    let crop_box = PdfRect {
        left: crop_box.left().value,
        bottom: crop_box.bottom().value,
        right: crop_box.right().value,
        top: crop_box.top().value,
    };
    let rotation = page
        .rotation()
        .map_err(|error| PdfError::Pdfium(format!("reading page rotation: {error}")))?
        .as_degrees() as i32;
    let pdf_rect = ui_to_pdf_rect(rect, crop_box, rotation).ok_or(PdfError::InvalidImageRect)?;
    if ![pdf_rect.left, pdf_rect.bottom, pdf_rect.right, pdf_rect.top]
        .into_iter()
        .all(f32::is_finite)
        || pdf_rect.right <= pdf_rect.left
        || pdf_rect.top <= pdf_rect.bottom
    {
        return Err(PdfError::InvalidImageRect);
    }

    // Counter-rotate the pixels so the stamp appears upright in the viewer.
    let image = match rotation.rem_euclid(360) {
        90 => image.rotate270(),
        180 => image.rotate180(),
        270 => image.rotate90(),
        _ => image,
    };
    let width = PdfPoints::new(pdf_rect.right - pdf_rect.left);
    let height = PdfPoints::new(pdf_rect.top - pdf_rect.bottom);
    page.objects_mut()
        .create_image_object(
            PdfPoints::new(pdf_rect.left),
            PdfPoints::new(pdf_rect.bottom),
            &image,
            Some(width),
            Some(height),
        )
        .map_err(|error| PdfError::Pdfium(format!("creating signature image: {error}")))?;
    page.regenerate_content()
        .map_err(|error| PdfError::Pdfium(format!("regenerating signature page: {error}")))?;
    Ok(())
}

/// Removes near-white pixels from an image and returns a tightly cropped PNG.
///
/// `threshold` is the brightness at which the alpha ramp begins. Pixels at or
/// below it remain opaque; white pixels become transparent.
pub fn remove_white_background(bytes: &[u8], threshold: u8) -> Result<Vec<u8>, PdfError> {
    if threshold == u8::MAX {
        return Err(PdfError::InvalidImage);
    }
    let mut image = image::load_from_memory(bytes)
        .map_err(|_| PdfError::InvalidImage)?
        .to_rgba8();
    let mut bounds: Option<(u32, u32, u32, u32)> = None;
    for (x, y, pixel) in image.enumerate_pixels_mut() {
        let [red, green, blue, original_alpha] = pixel.0;
        let whiteness = red.min(green).min(blue);
        let alpha = if whiteness <= threshold {
            original_alpha
        } else {
            let ramp = u16::from(u8::MAX - whiteness) * u16::from(u8::MAX)
                / u16::from(u8::MAX - threshold);
            (u16::from(original_alpha) * ramp / u16::from(u8::MAX)) as u8
        };
        pixel.0[3] = alpha;
        if alpha > 0 {
            bounds = Some(match bounds {
                Some((left, top, right, bottom)) => {
                    (left.min(x), top.min(y), right.max(x), bottom.max(y))
                }
                None => (x, y, x, y),
            });
        }
    }

    let Some((left, top, right, bottom)) = bounds else {
        return Err(PdfError::InvalidImage);
    };
    let margin = 4;
    let left = left.saturating_sub(margin);
    let top = top.saturating_sub(margin);
    let right = right.saturating_add(margin).min(image.width() - 1);
    let bottom = bottom.saturating_add(margin).min(image.height() - 1);
    let cropped =
        image::imageops::crop_imm(&image, left, top, right - left + 1, bottom - top + 1).to_image();
    encode_png(DynamicImage::ImageRgba8(cropped))
}

fn encode_png(image: DynamicImage) -> Result<Vec<u8>, PdfError> {
    let mut output = Cursor::new(Vec::new());
    image
        .write_to(&mut output, ImageFormat::Png)
        .map_err(|error| PdfError::Io(error.to_string()))?;
    Ok(output.into_inner())
}

#[cfg(test)]
mod tests {
    use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
    use std::io::Cursor;

    use super::remove_white_background;

    fn png(image: RgbaImage) -> Vec<u8> {
        let mut bytes = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(image)
            .write_to(&mut bytes, ImageFormat::Png)
            .expect("fixture image should encode");
        bytes.into_inner()
    }

    #[test]
    fn removes_white_background_with_a_soft_alpha_edge_and_crops_to_ink() {
        let mut image = RgbaImage::from_pixel(30, 20, Rgba([255, 255, 255, 255]));
        image.put_pixel(14, 10, Rgba([20, 20, 20, 255]));
        image.put_pixel(15, 10, Rgba([245, 245, 245, 255]));

        let result =
            remove_white_background(&png(image), 235).expect("white background should be removed");
        let decoded = image::load_from_memory(&result)
            .expect("processed signature should decode")
            .to_rgba8();
        let ink = decoded.get_pixel(14 - 10, 10 - 6);
        let edge = decoded.get_pixel(15 - 10, 10 - 6);
        assert_eq!(ink[3], 255);
        assert!(edge[3] > 0 && edge[3] < 255);
        assert!(decoded.width() < 30);
        assert!(decoded.height() < 20);
        assert_eq!(decoded.get_pixel(0, 0)[3], 0);
    }

    #[test]
    fn rejects_fully_white_images_and_invalid_thresholds() {
        let white = png(RgbaImage::from_pixel(8, 8, Rgba([255, 255, 255, 255])));
        assert!(remove_white_background(&white, 235).is_err());
        assert!(remove_white_background(&white, 255).is_err());
    }
}
