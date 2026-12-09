use std::{
    fs,
    io::{Cursor, Write},
    path::{Path, PathBuf},
};

use image::{
    DynamicImage, ImageBuffer, ImageDecoder, ImageReader, Rgb, RgbImage, Rgba,
    metadata::Orientation,
};
use lopdf::{Dictionary, Document, Object, Stream};

use crate::{DocMeta, Engine, PdfError};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ImageFormat {
    Png,
    Jpeg,
}

impl ImageFormat {
    fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
        }
    }

    fn image_format(self) -> image::ImageFormat {
        match self {
            Self::Png => image::ImageFormat::Png,
            Self::Jpeg => image::ImageFormat::Jpeg,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PageFit {
    /// Use the image's pixel dimensions as points, scaled by `dpi`.
    ImageSize,
    /// Center the entire image on an A4 page without changing aspect ratio.
    A4,
    /// Center the entire image on US Letter without changing aspect ratio.
    Letter,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImagesToPdfOptions {
    pub dpi: f32,
    pub page_fit: PageFit,
}

impl Default for ImagesToPdfOptions {
    fn default() -> Self {
        Self {
            dpi: 72.0,
            page_fit: PageFit::ImageSize,
        }
    }
}

/// Creates a PDF with one page per image, applying EXIF orientation first.
pub fn images_to_pdf(
    images: &[PathBuf],
    output: impl AsRef<Path>,
    options: ImagesToPdfOptions,
) -> Result<(), PdfError> {
    if images.is_empty() {
        return Err(PdfError::Tool(
            "select at least one image to create a PDF".to_owned(),
        ));
    }
    if !options.dpi.is_finite() || !(12.0..=1200.0).contains(&options.dpi) {
        return Err(PdfError::Tool(
            "image-to-PDF DPI must be between 12 and 1200".to_owned(),
        ));
    }

    let mut document = Document::with_version("1.5");
    let pages_id = document.new_object_id();
    let mut page_ids = Vec::with_capacity(images.len());
    for path in images {
        let image = decode_oriented_image(path)?;
        let (page_width, page_height) = match options.page_fit {
            PageFit::ImageSize => (
                image.width() as f32 * 72.0 / options.dpi,
                image.height() as f32 * 72.0 / options.dpi,
            ),
            PageFit::A4 => (595.28, 841.89),
            PageFit::Letter => (612.0, 792.0),
        };
        let (image_width, image_height) = match options.page_fit {
            PageFit::ImageSize => (page_width, page_height),
            PageFit::A4 | PageFit::Letter => {
                let scale =
                    (page_width / image.width() as f32).min(page_height / image.height() as f32);
                (image.width() as f32 * scale, image.height() as f32 * scale)
            }
        };
        let x = (page_width - image_width) / 2.0;
        let y = (page_height - image_height) / 2.0;
        let rgb = flatten_on_white(&image);
        let mut image_dictionary = Dictionary::new();
        image_dictionary.set("Type", Object::Name(b"XObject".to_vec()));
        image_dictionary.set("Subtype", Object::Name(b"Image".to_vec()));
        image_dictionary.set("Width", Object::Integer(i64::from(rgb.width())));
        image_dictionary.set("Height", Object::Integer(i64::from(rgb.height())));
        image_dictionary.set("ColorSpace", Object::Name(b"DeviceRGB".to_vec()));
        image_dictionary.set("BitsPerComponent", Object::Integer(8));
        let image_id = document.add_object(Stream::new(image_dictionary, rgb.into_raw()));

        let mut x_objects = Dictionary::new();
        x_objects.set("Im0", Object::Reference(image_id));
        let mut resources = Dictionary::new();
        resources.set("XObject", Object::Dictionary(x_objects));

        let content =
            format!("q\n{image_width:.4} 0 0 {image_height:.4} {x:.4} {y:.4} cm\n/Im0 Do\nQ\n");
        let content_id = document.add_object(Stream::new(Dictionary::new(), content.into_bytes()));
        let mut page = Dictionary::new();
        page.set("Type", Object::Name(b"Page".to_vec()));
        page.set("Parent", Object::Reference(pages_id));
        page.set(
            "MediaBox",
            Object::Array(vec![
                Object::Integer(0),
                Object::Integer(0),
                Object::Real(page_width),
                Object::Real(page_height),
            ]),
        );
        page.set("Resources", Object::Dictionary(resources));
        page.set("Contents", Object::Reference(content_id));
        page_ids.push(document.add_object(Object::Dictionary(page)));
    }

    let mut pages = Dictionary::new();
    pages.set("Type", Object::Name(b"Pages".to_vec()));
    pages.set(
        "Kids",
        Object::Array(page_ids.into_iter().map(Object::Reference).collect()),
    );
    pages.set("Count", Object::Integer(images.len() as i64));
    document.objects.insert(pages_id, Object::Dictionary(pages));
    let mut catalog = Dictionary::new();
    catalog.set("Type", Object::Name(b"Catalog".to_vec()));
    catalog.set("Pages", Object::Reference(pages_id));
    let catalog_id = document.add_object(Object::Dictionary(catalog));
    document.trailer.set("Root", Object::Reference(catalog_id));
    document.compress();

    let mut output_bytes = Cursor::new(Vec::new());
    document
        .save_to(&mut output_bytes)
        .map_err(|error| PdfError::Tool(error.to_string()))?;
    write_atomically(output.as_ref(), output_bytes.get_ref())
}

/// Renders each PDF page to a numbered image file and returns their paths.
pub async fn pdf_to_images(
    engine: &Engine,
    input: impl AsRef<Path>,
    output_directory: impl AsRef<Path>,
    dpi: f32,
    format: ImageFormat,
    password: Option<&str>,
) -> Result<Vec<PathBuf>, PdfError> {
    validate_dpi(dpi, "PDF-to-image")?;
    let meta = engine
        .open(input.as_ref().to_path_buf(), password.map(str::to_owned))
        .await?;
    let result = pdf_to_images_from_document(engine, &meta, output_directory, dpi, format).await;
    let close_result = engine.close(meta.id).await;
    match (result, close_result) {
        (Err(error), _) => Err(error),
        (Ok(_), Err(error)) => Err(error),
        (Ok(paths), Ok(())) => Ok(paths),
    }
}

/// Renders all pages from an already-open document without reopening its source path.
pub async fn pdf_to_images_from_document(
    engine: &Engine,
    document: &DocMeta,
    output_directory: impl AsRef<Path>,
    dpi: f32,
    format: ImageFormat,
) -> Result<Vec<PathBuf>, PdfError> {
    validate_dpi(dpi, "PDF-to-image")?;
    if document.page_count == 0 {
        return Err(PdfError::EmptyPageSelection);
    }
    let scale = dpi / 72.0;
    for page in &document.page_sizes {
        crate::worker::validate_render_size(page.width_pt, page.height_pt, scale)?;
    }
    let output_directory = output_directory.as_ref();
    fs::create_dir_all(output_directory).map_err(|error| PdfError::Io(error.to_string()))?;
    let mut paths = Vec::with_capacity(document.page_count as usize);
    for index in 0..document.page_count {
        let bitmap = engine.render_page(document.id, index, scale).await?;
        let image =
            ImageBuffer::<Rgba<u8>, _>::from_raw(bitmap.width, bitmap.height, bitmap.pixels)
                .ok_or_else(|| {
                    PdfError::Tool("PDF renderer returned an invalid image buffer".to_owned())
                })?;
        let path = output_directory.join(format!("page-{:04}.{}", index + 1, format.extension()));
        DynamicImage::ImageRgba8(image)
            .save_with_format(&path, format.image_format())
            .map_err(|error| PdfError::Io(error.to_string()))?;
        paths.push(path);
    }
    Ok(paths)
}

fn validate_dpi(dpi: f32, label: &str) -> Result<(), PdfError> {
    if !dpi.is_finite() || !(12.0..=1200.0).contains(&dpi) {
        return Err(PdfError::Tool(format!(
            "{label} DPI must be between 12 and 1200"
        )));
    }
    Ok(())
}

fn decode_oriented_image(path: &Path) -> Result<DynamicImage, PdfError> {
    let reader = ImageReader::open(path).map_err(|error| PdfError::Io(error.to_string()))?;
    let mut decoder = reader
        .into_decoder()
        .map_err(|error| PdfError::Tool(error.to_string()))?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut image =
        DynamicImage::from_decoder(decoder).map_err(|error| PdfError::Tool(error.to_string()))?;
    image.apply_orientation(orientation);
    Ok(image)
}

fn flatten_on_white(image: &DynamicImage) -> RgbImage {
    let rgba = image.to_rgba8();
    ImageBuffer::from_fn(rgba.width(), rgba.height(), |x, y| {
        let source = rgba.get_pixel(x, y);
        let alpha = u16::from(source[3]);
        let blend = |channel: u8| ((u16::from(channel) * alpha + 255 * (255 - alpha)) / 255) as u8;
        Rgb([blend(source[0]), blend(source[1]), blend(source[2])])
    })
}

fn write_atomically(path: &Path, bytes: &[u8]) -> Result<(), PdfError> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(|error| PdfError::Io(error.to_string()))?;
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
