use std::{
    collections::HashSet,
    fs,
    io::{Cursor, Write},
    path::Path,
};

use lopdf::{
    Dictionary, Document, Object, ObjectId,
    content::{Content, Operation},
};

use crate::{
    PdfError,
    geometry::{PdfRect, UiRect, ui_to_pdf_rect},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PageNumberPosition {
    BottomLeft,
    TopLeft,
    BottomCenter,
    BottomRight,
    TopCenter,
    TopRight,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PageNumberOptions {
    /// Replaces `{page}` and `{total}` with one-based page numbers.
    pub format: String,
    pub font_size: f32,
    pub margin: f32,
    pub position: PageNumberPosition,
}

impl Default for PageNumberOptions {
    fn default() -> Self {
        Self {
            format: "{page} / {total}".to_owned(),
            font_size: 10.0,
            margin: 24.0,
            position: PageNumberPosition::BottomRight,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct WatermarkOptions {
    pub text: String,
    pub font_size: f32,
    /// Opacity from 0.0 (invisible) to 1.0 (opaque).
    pub opacity: f32,
    /// Rotation in degrees as seen on the page (positive is clockwise).
    pub rotation_degrees: f32,
}

impl Default for WatermarkOptions {
    fn default() -> Self {
        Self {
            text: "DRAFT".to_owned(),
            font_size: 64.0,
            opacity: 0.22,
            rotation_degrees: -45.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CropMargins {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

/// Adds page numbers as standard Helvetica page content.
pub fn add_page_numbers(
    input: impl AsRef<Path>,
    output: impl AsRef<Path>,
    options: &PageNumberOptions,
) -> Result<(), PdfError> {
    add_page_numbers_from(input, output, options, 1)
}

pub fn add_page_numbers_from(
    input: impl AsRef<Path>,
    output: impl AsRef<Path>,
    options: &PageNumberOptions,
    start: u32,
) -> Result<(), PdfError> {
    validate_text_options(&options.format, options.font_size)?;
    if !options.margin.is_finite() || options.margin < 0.0 {
        return Err(PdfError::Tool(
            "page-number margin must be finite and non-negative".to_owned(),
        ));
    }
    let mut document = load_document(input.as_ref())?;
    let pages = document.get_pages();
    if pages.is_empty() {
        return Err(PdfError::EmptyPageSelection);
    }
    let font_id = add_helvetica(&mut document);
    let total = pages.len();
    for (page_number, page_id) in pages {
        let text = options
            .format
            .replace(
                "{page}",
                &(u64::from(page_number) + u64::from(start) - 1).to_string(),
            )
            .replace("{total}", &total.to_string());
        let crop = get_page_rect(&document, page_id, b"CropBox")
            .or_else(|_| get_page_rect(&document, page_id, b"MediaBox"))?;
        let rotation = get_page_rotation(&document, page_id)?;
        let (display_width, display_height) = visible_dimensions(crop, rotation);
        let text_width = approximate_text_width(&text, options.font_size);
        let left = match options.position {
            PageNumberPosition::BottomLeft | PageNumberPosition::TopLeft => options.margin,
            PageNumberPosition::BottomCenter | PageNumberPosition::TopCenter => {
                (display_width - text_width) / 2.0
            }
            PageNumberPosition::BottomRight | PageNumberPosition::TopRight => {
                display_width - options.margin - text_width
            }
        };
        let top = match options.position {
            PageNumberPosition::BottomLeft
            | PageNumberPosition::BottomCenter
            | PageNumberPosition::BottomRight => {
                display_height - options.margin - options.font_size
            }
            PageNumberPosition::TopLeft
            | PageNumberPosition::TopCenter
            | PageNumberPosition::TopRight => options.margin,
        };
        let visible = UiRect {
            left,
            top,
            right: left + text_width.max(1.0),
            bottom: top + options.font_size,
        };
        let _rect = ui_to_pdf_rect(visible, crop, rotation).ok_or(PdfError::InvalidImageRect)?;
        let (x, y) = visible_to_pdf_point(crop, rotation, visible.left, visible.bottom);
        let font_name = add_font_resource(&mut document, page_id, font_id)?;
        let matrix = text_matrix(rotation, 0.0);
        let content = text_content(&text, &font_name, options.font_size, x, y, matrix, None)?;
        document
            .add_page_contents(page_id, content)
            .map_err(|error| PdfError::Tool(error.to_string()))?;
    }
    save_document(&mut document, output.as_ref())
}

/// Adds a centered, translucent text watermark to every page.
pub fn add_text_watermark(
    input: impl AsRef<Path>,
    output: impl AsRef<Path>,
    options: &WatermarkOptions,
) -> Result<(), PdfError> {
    validate_text_options(&options.text, options.font_size)?;
    if !options.opacity.is_finite() || !(0.0..=1.0).contains(&options.opacity) {
        return Err(PdfError::Tool(
            "watermark opacity must be between 0 and 1".to_owned(),
        ));
    }
    if !options.rotation_degrees.is_finite() {
        return Err(PdfError::Tool(
            "watermark rotation must be finite".to_owned(),
        ));
    }
    let mut document = load_document(input.as_ref())?;
    let pages = document.get_pages();
    if pages.is_empty() {
        return Err(PdfError::EmptyPageSelection);
    }
    let font_id = add_helvetica(&mut document);
    let graphics_id = document.add_object(watermark_graphics_state(options.opacity));
    for (_, page_id) in pages {
        let crop = get_page_rect(&document, page_id, b"CropBox")
            .or_else(|_| get_page_rect(&document, page_id, b"MediaBox"))?;
        let rotation = get_page_rotation(&document, page_id)?;
        let (display_width, display_height) = visible_dimensions(crop, rotation);
        let text_width = approximate_text_width(&options.text, options.font_size);
        let visible = UiRect {
            left: (display_width - text_width) / 2.0,
            top: (display_height - options.font_size) / 2.0,
            right: (display_width + text_width) / 2.0,
            bottom: (display_height + options.font_size) / 2.0,
        };
        let _rect = ui_to_pdf_rect(visible, crop, rotation).ok_or(PdfError::InvalidImageRect)?;
        let font_name = add_font_resource(&mut document, page_id, font_id)?;
        let graphics_name = add_graphics_resource(&mut document, page_id, graphics_id)?;
        let matrix = text_matrix(rotation, -options.rotation_degrees);
        let center_x = display_width / 2.0;
        let center_y = display_height / 2.0;
        let (mut x, mut y) = visible_to_pdf_point(crop, rotation, center_x, center_y);
        x -= text_width * matrix[0] / 2.0 + options.font_size * 0.3 * matrix[2];
        y -= text_width * matrix[1] / 2.0 + options.font_size * 0.3 * matrix[3];
        let content = text_content(
            &options.text,
            &font_name,
            options.font_size,
            x,
            y,
            matrix,
            Some(&graphics_name),
        )?;
        document
            .add_page_contents(page_id, content)
            .map_err(|error| PdfError::Tool(error.to_string()))?;
    }
    save_document(&mut document, output.as_ref())
}

/// Sets a non-destructive CropBox from visible-page margins, preserving MediaBox.
pub fn crop_pdf(
    input: impl AsRef<Path>,
    output: impl AsRef<Path>,
    margins: CropMargins,
) -> Result<(), PdfError> {
    crop_pdf_page(input, output, margins, None)
}

pub fn crop_pdf_page(
    input: impl AsRef<Path>,
    output: impl AsRef<Path>,
    margins: CropMargins,
    page: Option<u32>,
) -> Result<(), PdfError> {
    let values = [margins.left, margins.top, margins.right, margins.bottom];
    if !values.into_iter().all(f32::is_finite) || values.into_iter().any(|value| value < 0.0) {
        return Err(PdfError::Tool(
            "crop margins must be finite and non-negative".to_owned(),
        ));
    }
    let mut document = load_document(input.as_ref())?;
    let mut page_ids: Vec<_> = document.get_pages().into_values().collect();
    if page_ids.is_empty() {
        return Err(PdfError::EmptyPageSelection);
    }
    if let Some(page) = page {
        let id = *page_ids
            .get(page as usize)
            .ok_or(PdfError::PageOutOfBounds {
                page,
                page_count: page_ids.len() as u32,
            })?;
        page_ids = vec![id];
    }
    for page_id in page_ids {
        let media = get_page_rect(&document, page_id, b"MediaBox")?;
        let base = get_page_rect(&document, page_id, b"CropBox").unwrap_or(media);
        let rotation = get_page_rotation(&document, page_id)?;
        let (display_width, display_height) = visible_dimensions(base, rotation);
        if margins.left + margins.right >= display_width
            || margins.top + margins.bottom >= display_height
        {
            return Err(PdfError::Tool(
                "crop margins remove the entire visible page".to_owned(),
            ));
        }
        let visible = UiRect {
            left: margins.left,
            top: margins.top,
            right: display_width - margins.right,
            bottom: display_height - margins.bottom,
        };
        let crop = ui_to_pdf_rect(visible, base, rotation).ok_or(PdfError::InvalidImageRect)?;
        document
            .get_object_mut(page_id)
            .and_then(Object::as_dict_mut)
            .map_err(|error| PdfError::Tool(error.to_string()))?
            .set(
                "CropBox",
                Object::Array(vec![
                    Object::Real(crop.left),
                    Object::Real(crop.bottom),
                    Object::Real(crop.right),
                    Object::Real(crop.top),
                ]),
            );
    }
    save_document(&mut document, output.as_ref())
}

fn validate_text_options(text: &str, font_size: f32) -> Result<(), PdfError> {
    if text.is_empty() || !text.bytes().all(|byte| (b' '..=b'~').contains(&byte)) {
        return Err(PdfError::Tool(
            "PDF text must be non-empty ASCII when using the built-in Helvetica font".to_owned(),
        ));
    }
    if !font_size.is_finite() || !(1.0..=500.0).contains(&font_size) {
        return Err(PdfError::Tool(
            "font size must be between 1 and 500 points".to_owned(),
        ));
    }
    Ok(())
}

fn visible_dimensions(crop: PdfRect, rotation: i32) -> (f32, f32) {
    let width = crop.right - crop.left;
    let height = crop.top - crop.bottom;
    match rotation.rem_euclid(360) {
        90 | 270 => (height, width),
        _ => (width, height),
    }
}

fn visible_to_pdf_point(crop: PdfRect, rotation: i32, x: f32, y: f32) -> (f32, f32) {
    let width = crop.right - crop.left;
    let height = crop.top - crop.bottom;
    match rotation.rem_euclid(360) {
        0 => (crop.left + x, crop.top - y),
        90 => (crop.left + y, crop.bottom + x),
        180 => (crop.left + width - x, crop.bottom + height - y),
        270 => (crop.left + width - y, crop.bottom + height - x),
        _ => (f32::NAN, f32::NAN),
    }
}

fn approximate_text_width(text: &str, font_size: f32) -> f32 {
    text.len() as f32 * font_size * 0.56
}

fn text_matrix(rotation: i32, requested_rotation: f32) -> [f32; 4] {
    let angle = (requested_rotation + rotation as f32).to_radians();
    let cosine = angle.cos();
    let sine = angle.sin();
    [cosine, sine, -sine, cosine]
}

fn text_content(
    text: &str,
    font_name: &[u8],
    font_size: f32,
    x: f32,
    y: f32,
    matrix: [f32; 4],
    graphics_name: Option<&[u8]>,
) -> Result<Vec<u8>, PdfError> {
    let mut operations = vec![Operation::new("q", vec![])];
    if let Some(name) = graphics_name {
        operations.push(Operation::new("gs", vec![Object::Name(name.to_vec())]));
    }
    operations.extend([
        Operation::new("BT", vec![]),
        Operation::new(
            "Tf",
            vec![Object::Name(font_name.to_vec()), Object::Real(font_size)],
        ),
        Operation::new(
            "Tm",
            vec![
                Object::Real(matrix[0]),
                Object::Real(matrix[1]),
                Object::Real(matrix[2]),
                Object::Real(matrix[3]),
                Object::Real(x),
                Object::Real(y),
            ],
        ),
        Operation::new("Tj", vec![Object::string_literal(text.as_bytes().to_vec())]),
        Operation::new("ET", vec![]),
        Operation::new("Q", vec![]),
    ]);
    Content { operations }
        .encode()
        .map_err(|error| PdfError::Tool(error.to_string()))
}

fn add_helvetica(document: &mut Document) -> ObjectId {
    let mut font = Dictionary::new();
    font.set("Type", Object::Name(b"Font".to_vec()));
    font.set("Subtype", Object::Name(b"Type1".to_vec()));
    font.set("BaseFont", Object::Name(b"Helvetica".to_vec()));
    document.add_object(Object::Dictionary(font))
}

fn watermark_graphics_state(opacity: f32) -> Object {
    let mut graphics = Dictionary::new();
    graphics.set("Type", Object::Name(b"ExtGState".to_vec()));
    graphics.set("ca", Object::Real(opacity));
    graphics.set("CA", Object::Real(opacity));
    Object::Dictionary(graphics)
}

fn add_font_resource(
    document: &mut Document,
    page_id: ObjectId,
    font_id: ObjectId,
) -> Result<Vec<u8>, PdfError> {
    let mut resources = inherited_dictionary(document, page_id, b"Resources")?;
    let mut fonts = nested_dictionary(document, &resources, b"Font")?;
    let key = unique_name(&fonts, b"SansonHelvetica");
    fonts.set(key.clone(), Object::Reference(font_id));
    resources.set("Font", Object::Dictionary(fonts));
    set_page_resources(document, page_id, resources)?;
    Ok(key)
}

fn add_graphics_resource(
    document: &mut Document,
    page_id: ObjectId,
    graphics_id: ObjectId,
) -> Result<Vec<u8>, PdfError> {
    let mut resources = inherited_dictionary(document, page_id, b"Resources")?;
    let mut graphics = nested_dictionary(document, &resources, b"ExtGState")?;
    let key = unique_name(&graphics, b"SansonOpacity");
    graphics.set(key.clone(), Object::Reference(graphics_id));
    resources.set("ExtGState", Object::Dictionary(graphics));
    set_page_resources(document, page_id, resources)?;
    Ok(key)
}

fn nested_dictionary(
    document: &Document,
    parent: &Dictionary,
    key: &[u8],
) -> Result<Dictionary, PdfError> {
    let Ok(value) = parent.get(key) else {
        return Ok(Dictionary::new());
    };
    resolve_object(document, value)?
        .as_dict()
        .cloned()
        .map_err(|error| PdfError::Tool(error.to_string()))
}

fn inherited_dictionary(
    document: &Document,
    page_id: ObjectId,
    key: &[u8],
) -> Result<Dictionary, PdfError> {
    inherited_object(document, page_id, key)?
        .map(|object| {
            object
                .as_dict()
                .cloned()
                .map_err(|error| PdfError::Tool(error.to_string()))
        })
        .transpose()
        .map(|dictionary| dictionary.unwrap_or_default())
}

fn set_page_resources(
    document: &mut Document,
    page_id: ObjectId,
    resources: Dictionary,
) -> Result<(), PdfError> {
    document
        .get_object_mut(page_id)
        .and_then(Object::as_dict_mut)
        .map_err(|error| PdfError::Tool(error.to_string()))?
        .set("Resources", Object::Dictionary(resources));
    Ok(())
}

fn unique_name(dictionary: &Dictionary, base: &[u8]) -> Vec<u8> {
    if !dictionary.has(base) {
        return base.to_vec();
    }
    for index in 1..u32::MAX {
        let name = format!("{}{}", String::from_utf8_lossy(base), index).into_bytes();
        if !dictionary.has(&name) {
            return name;
        }
    }
    base.to_vec()
}

fn inherited_object(
    document: &Document,
    page_id: ObjectId,
    key: &[u8],
) -> Result<Option<Object>, PdfError> {
    let mut current = page_id;
    let mut visited = HashSet::new();
    loop {
        if !visited.insert(current) {
            return Err(PdfError::Tool(
                "page tree contains a reference cycle".to_owned(),
            ));
        }
        let dictionary = document
            .get_dictionary(current)
            .map_err(|error| PdfError::Tool(error.to_string()))?;
        if let Ok(value) = dictionary.get(key) {
            return resolve_object(document, value).map(Some);
        }
        let Ok(parent) = dictionary.get(b"Parent").and_then(Object::as_reference) else {
            return Ok(None);
        };
        current = parent;
    }
}

fn resolve_object(document: &Document, object: &Object) -> Result<Object, PdfError> {
    let mut current = object.clone();
    let mut visited = HashSet::new();
    loop {
        match current {
            Object::Reference(id) => {
                if !visited.insert(id) {
                    return Err(PdfError::Tool(
                        "PDF object contains a reference cycle".to_owned(),
                    ));
                }
                current = document
                    .get_object(id)
                    .map_err(|error| PdfError::Tool(error.to_string()))?
                    .clone();
            }
            _ => return Ok(current),
        }
    }
}

fn get_page_rect(document: &Document, page_id: ObjectId, key: &[u8]) -> Result<PdfRect, PdfError> {
    let object = inherited_object(document, page_id, key)?
        .ok_or_else(|| PdfError::Tool("page has no bounding box".to_owned()))?;
    let values = object
        .as_array()
        .map_err(|error| PdfError::Tool(error.to_string()))?;
    if values.len() != 4 {
        return Err(PdfError::Tool("page bounding box is malformed".to_owned()));
    }
    let numbers = values
        .iter()
        .map(|value| {
            value
                .as_float()
                .map_err(|error| PdfError::Tool(error.to_string()))
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(PdfRect {
        left: numbers[0],
        bottom: numbers[1],
        right: numbers[2],
        top: numbers[3],
    })
}

fn get_page_rotation(document: &Document, page_id: ObjectId) -> Result<i32, PdfError> {
    let rotation = inherited_object(document, page_id, b"Rotate")?
        .map(|value| {
            value
                .as_i64()
                .map_err(|error| PdfError::Tool(error.to_string()))
        })
        .transpose()?
        .unwrap_or(0);
    let rotation = i32::try_from(rotation)
        .map_err(|_| PdfError::Tool("page rotation is outside the supported range".to_owned()))?;
    if rotation.rem_euclid(90) != 0 {
        return Err(PdfError::Tool(
            "page rotation must be a multiple of 90 degrees".to_owned(),
        ));
    }
    Ok(rotation)
}

fn load_document(path: &Path) -> Result<Document, PdfError> {
    let bytes = fs::read(path).map_err(|error| PdfError::Io(error.to_string()))?;
    Document::load_mem(&bytes).map_err(|error| PdfError::Tool(error.to_string()))
}

fn save_document(document: &mut Document, path: &Path) -> Result<(), PdfError> {
    let mut bytes = Cursor::new(Vec::new());
    document
        .save_to(&mut bytes)
        .map_err(|error| PdfError::Tool(error.to_string()))?;
    write_atomically(path, bytes.get_ref())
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
