use std::{
    path::PathBuf,
    sync::{Mutex, MutexGuard, OnceLock},
};

use futures::executor::block_on;
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
use sanson_core::geometry::UiRect;
use sanson_core::{
    DocumentSession, Engine, FieldValue, FormFieldKind, PageEdit, PdfError, parse_page_range,
    tools::{
        CropMargins, ImageFormat as PdfImageFormat, ImagesToPdfOptions, PageFit, PageNumberOptions,
        PageNumberPosition, ProtectOptions, ProtectPermissions, RepairMethod, SplitMode,
        TextFormat, WatermarkOptions, add_page_numbers, add_text_watermark, crop_pdf, extract_text,
        images_to_pdf, pdf_to_images, protect_pdf, repair_pdf, split_pdf, unlock_pdf,
    },
};

static PDFIUM_TEST_LOCK: Mutex<()> = Mutex::new(());
static PDFIUM_ENGINE: OnceLock<Engine> = OnceLock::new();

fn lock_pdfium() -> MutexGuard<'static, ()> {
    PDFIUM_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn test_engine() -> Engine {
    PDFIUM_ENGINE
        .get_or_init(|| Engine::start().expect("PDFium should be installed for smoke tests"))
        .clone()
}

#[test]
fn document_session_restores_page_edits_and_tracks_the_saved_content() {
    let _pdfium_guard = lock_pdfium();
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test-files/sample.pdf");
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("open.pdf");
    let mut source = lopdf::Document::load(&fixture).unwrap();
    let info = source.add_object(
        lopdf::dictionary! { "Title" => lopdf::Object::string_literal("Session fixture") },
    );
    source.trailer.set("Info", info);
    source.save(&path).unwrap();
    let engine = test_engine();
    let session = block_on(DocumentSession::open(engine.clone(), path.clone(), None)).unwrap();
    let original = session.info();
    let rotated = session
        .apply(PageEdit::Rotate {
            pages: vec![0],
            degrees: 90,
        })
        .unwrap();
    assert_ne!(rotated.document.page_sizes, original.document.page_sizes);
    assert_eq!(rotated.document.id, original.document.id);
    assert!(rotated.document.dirty);
    assert!(matches!(
        session.apply(PageEdit::Delete { pages: vec![0] }),
        Err(PdfError::CannotDeleteAllPages)
    ));
    assert_eq!(session.info().revision, rotated.revision);
    let undo = session.undo().unwrap();
    assert!(!undo.document.dirty);
    assert_eq!(undo.document.page_sizes, original.document.page_sizes);
    assert_eq!(undo.redo_label, Some("Rotate Pages"));
    assert_eq!(
        session.redo().unwrap().document.page_sizes,
        rotated.document.page_sizes
    );

    let merged = session
        .apply(PageEdit::Merge {
            other: fixture,
            insert_at: 1,
        })
        .unwrap();
    assert_eq!(merged.document.page_count, 2);
    assert_eq!(session.undo().unwrap().document.page_count, 1);
    assert_eq!(session.redo().unwrap().document.page_count, 2);
    let reordered = session
        .apply(PageEdit::Reorder { order: vec![1, 0] })
        .unwrap();
    assert_eq!(
        reordered.document.page_sizes[0],
        original.document.page_sizes[0]
    );
    assert_eq!(
        session.undo().unwrap().document.page_sizes,
        merged.document.page_sizes
    );
    assert_eq!(
        session.redo().unwrap().document.page_sizes,
        reordered.document.page_sizes
    );

    let deleted = session.apply(PageEdit::Delete { pages: vec![0] }).unwrap();
    assert_eq!(deleted.document.page_sizes, rotated.document.page_sizes);
    assert_eq!(session.undo().unwrap().document.page_count, 2);
    assert_eq!(session.redo().unwrap().document.page_count, 1);
    assert!(matches!(
        session.extract(vec![0], path.clone()),
        Err(PdfError::OutputIsSource)
    ));
    let extracted = temp.path().join("extracted.pdf");
    session.extract(vec![0], extracted.clone()).unwrap();
    assert!(session.info().document.dirty);
    assert!(!session.save(path.clone()).unwrap().document.dirty);
    assert!(session.undo().unwrap().document.dirty);
    assert!(!session.redo().unwrap().document.dirty);
    let saved_pdf = lopdf::Document::load(&path).unwrap();
    let info = saved_pdf
        .trailer
        .get(b"Info")
        .unwrap()
        .as_reference()
        .unwrap();
    assert_eq!(
        saved_pdf
            .get_dictionary(info)
            .unwrap()
            .get(b"Title")
            .unwrap()
            .as_str()
            .unwrap(),
        b"Session fixture"
    );
    for output in [path, extracted] {
        let reopened = block_on(engine.open(output, None)).unwrap();
        assert_eq!(reopened.page_sizes, rotated.document.page_sizes);
        block_on(engine.close(reopened.id)).unwrap();
    }
}

#[test]
fn opens_and_renders_the_sample_pdf_on_the_worker() {
    let _pdfium_guard = lock_pdfium();
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("test-files")
        .join("sample.pdf");

    let engine = test_engine();
    let meta = block_on(engine.open(workspace, None)).expect("sample PDF should open");
    assert_eq!(meta.page_count, 1);
    assert_eq!(meta.page_sizes[0].width_pt, 612.0);
    assert_eq!(meta.page_sizes[0].height_pt, 792.0);
    assert!(!meta.encrypted);
    assert!(
        block_on(engine.form_fields(meta.id))
            .expect("form fields should be inspectable")
            .is_empty()
    );

    let bitmap =
        block_on(engine.render_page(meta.id, 0, 0.5)).expect("sample PDF page should render");
    assert_eq!((bitmap.width, bitmap.height), (306, 396));
    assert_eq!(
        bitmap.pixels.len(),
        (bitmap.width * bitmap.height * 4) as usize
    );
    let thumbnail =
        block_on(engine.thumbnail(meta.id, 0, 160)).expect("sample PDF thumbnail should render");
    assert!(thumbnail.width.max(thumbnail.height) <= 160);
    assert_eq!(
        thumbnail.pixels.len(),
        (thumbnail.width * thumbnail.height * 4) as usize
    );
    assert!(matches!(
        block_on(engine.thumbnail(meta.id, 0, 0)),
        Err(PdfError::InvalidThumbnailSize)
    ));
    assert!(matches!(
        block_on(engine.render_page(meta.id, 0, 0.0)),
        Err(PdfError::InvalidScale)
    ));
    assert!(matches!(
        block_on(engine.render_page(meta.id, 0, 10.0)),
        Err(PdfError::RenderTooLarge)
    ));
    assert!(matches!(
        block_on(engine.thumbnail(meta.id, 0, 6_000)),
        Err(PdfError::RenderTooLarge)
    ));
    assert_eq!(
        block_on(engine.render_page(meta.id, 0, 0.5))
            .expect("worker should continue after a rejected oversized render")
            .width,
        306
    );
    assert!(matches!(
        block_on(engine.render_page(meta.id, 1, 0.5)),
        Err(PdfError::PageOutOfBounds {
            page: 1,
            page_count: 1
        })
    ));

    let stale_ticket = engine.begin_render(meta.id, 0);
    let current_ticket = engine.begin_render(meta.id, 0);
    assert!(
        block_on(engine.render_page_with_ticket(stale_ticket, 0.5))
            .expect("stale render should be skipped")
            .is_none()
    );
    assert!(
        block_on(engine.render_page_with_ticket(current_ticket, 0.5))
            .expect("latest render should complete")
            .is_some()
    );

    let stale_thumbnail = engine.begin_thumbnail(meta.id, 0);
    let current_thumbnail = engine.begin_thumbnail(meta.id, 0);
    assert!(
        block_on(engine.thumbnail_with_ticket(stale_thumbnail, 160))
            .expect("stale thumbnail should be skipped")
            .is_none()
    );
    assert!(
        block_on(engine.thumbnail_with_ticket(current_thumbnail, 160))
            .expect("latest thumbnail should complete")
            .is_some()
    );

    block_on(engine.close(meta.id)).expect("document should close");
    assert!(matches!(
        block_on(engine.render_page(meta.id, 0, 0.5)),
        Err(PdfError::UnknownDocument(_))
    ));

    let multipage_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("test-files")
        .join("multipage-220.pdf");
    let multipage =
        block_on(engine.open(multipage_path, None)).expect("synthetic multipage PDF should open");
    assert_eq!(multipage.page_count, 220);
    let final_page = block_on(engine.render_page(multipage.id, 219, 0.25))
        .expect("the last page in a long document should render");
    assert!(final_page.width > 0 && final_page.height > 0);
    block_on(engine.close(multipage.id)).expect("multipage document should close");
}

#[test]
fn page_operations_save_extract_merge_and_round_trip() {
    let _pdfium_guard = lock_pdfium();
    let directory = tempfile::tempdir().expect("temporary test directory should be created");
    let source_path = directory.path().join("operations.pdf");
    write_test_pdf(
        &source_path,
        &[(612, 792), (400, 500), (300, 600), (700, 800)],
    );

    assert_eq!(
        parse_page_range("4, 2-3", 4).expect("page range should parse"),
        vec![3, 1, 2]
    );
    assert!(matches!(
        parse_page_range("1,5", 4),
        Err(PdfError::PageOutOfBounds { .. })
    ));

    let engine = test_engine();
    let mut meta =
        block_on(engine.open(source_path.clone(), None)).expect("operation fixture should open");
    assert_eq!(meta.page_count, 4);
    assert!(matches!(
        block_on(engine.delete_pages(meta.id, Vec::new())),
        Err(PdfError::EmptyPageSelection)
    ));
    assert!(matches!(
        block_on(engine.delete_pages(meta.id, vec![0, 0])),
        Err(PdfError::DuplicatePage { page: 1 })
    ));

    meta =
        block_on(engine.rotate_pages(meta.id, vec![1], 90)).expect("page should rotate clockwise");
    assert_eq!(meta.page_sizes[1].width_pt, 500.0);
    assert_eq!(meta.page_sizes[1].height_pt, 400.0);
    meta = block_on(engine.rotate_pages(meta.id, vec![1], -90))
        .expect("page should rotate back counter-clockwise");
    assert_eq!(meta.page_sizes[1].width_pt, 400.0);
    assert_eq!(meta.page_sizes[1].height_pt, 500.0);
    assert!(matches!(
        block_on(engine.rotate_pages(meta.id, vec![0], 45)),
        Err(PdfError::InvalidRotation)
    ));

    meta = block_on(engine.reorder_pages(meta.id, vec![3, 1, 0, 2]))
        .expect("page order should change");
    assert_eq!(
        meta.page_sizes
            .iter()
            .map(|size| (size.width_pt, size.height_pt))
            .collect::<Vec<_>>(),
        vec![
            (700.0, 800.0),
            (400.0, 500.0),
            (612.0, 792.0),
            (300.0, 600.0)
        ]
    );
    assert!(matches!(
        block_on(engine.reorder_pages(meta.id, vec![0, 1, 1, 3])),
        Err(PdfError::DuplicatePage { .. })
    ));
    assert!(matches!(
        block_on(engine.reorder_pages(meta.id, vec![0, 1])),
        Err(PdfError::InvalidPageOrder)
    ));

    meta = block_on(engine.delete_pages(meta.id, vec![1, 3]))
        .expect("selected pages should be deleted");
    assert_eq!(meta.page_count, 2);
    assert_eq!(
        meta.page_sizes
            .iter()
            .map(|size| (size.width_pt, size.height_pt))
            .collect::<Vec<_>>(),
        vec![(700.0, 800.0), (612.0, 792.0)]
    );
    assert!(matches!(
        block_on(engine.delete_pages(meta.id, vec![0, 1])),
        Err(PdfError::CannotDeleteAllPages)
    ));

    let extracted_path = directory.path().join("extracted.pdf");
    block_on(engine.extract_pages(meta.id, vec![1, 0], extracted_path.clone()))
        .expect("selected pages should extract");
    let extracted =
        block_on(engine.open(extracted_path.clone(), None)).expect("extracted PDF should reopen");
    assert_eq!(
        extracted
            .page_sizes
            .iter()
            .map(|size| (size.width_pt, size.height_pt))
            .collect::<Vec<_>>(),
        vec![(612.0, 792.0), (700.0, 800.0)]
    );
    assert!(matches!(
        block_on(engine.extract_pages(
            meta.id,
            vec![1, 1],
            directory.path().join("bad-extract.pdf")
        )),
        Err(PdfError::DuplicatePage { page: 2 })
    ));

    let saved_path = directory.path().join("saved-in-place.pdf");
    block_on(engine.save(meta.id, source_path.clone()))
        .expect("saving over the open source path should work");
    let saved = block_on(engine.open(source_path.clone(), None)).expect("saved PDF should reopen");
    assert_eq!(saved.page_count, 2);

    assert!(matches!(
        block_on(engine.merge_from(meta.id, extracted_path.clone(), 99)),
        Err(PdfError::InvalidInsertIndex { .. })
    ));
    meta = block_on(engine.merge_from(meta.id, extracted_path, 1))
        .expect("another PDF should merge at the requested index");
    assert_eq!(
        meta.page_sizes
            .iter()
            .map(|size| (size.width_pt, size.height_pt))
            .collect::<Vec<_>>(),
        vec![
            (700.0, 800.0),
            (612.0, 792.0),
            (700.0, 800.0),
            (612.0, 792.0)
        ]
    );
    block_on(engine.save(meta.id, saved_path.clone())).expect("merged PDF should save");
    let merged = block_on(engine.open(saved_path, None)).expect("merged PDF should reopen");
    assert_eq!(merged.page_count, 4);

    for id in [meta.id, extracted.id, saved.id, merged.id] {
        block_on(engine.close(id)).expect("test document should close");
    }
}

#[test]
fn session_form_edits_coalesce_and_survive_save_and_flatten_undo() {
    let _pdfium_guard = lock_pdfium();
    let engine = test_engine();
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test-files/form-sample.pdf");
    let directory = tempfile::tempdir().unwrap();
    let output = directory.path().join("filled.pdf");
    let session = block_on(DocumentSession::open(engine.clone(), path, None)).unwrap();
    let initial = session.info();
    let fields = &initial.fields;
    for value in ["First draft", "Final name"] {
        let changed = session
            .set_field(fields[0].id, FieldValue::Text(value.to_owned()))
            .unwrap();
        assert_eq!(changed.fields[0].value, value);
        assert_eq!(changed.page_revision, initial.page_revision);
    }
    assert_eq!(session.undo().unwrap().fields, *fields);
    assert_eq!(session.redo().unwrap().fields[0].value, "Final name");
    for (index, value) in [
        (1, FieldValue::Checked(true)),
        (2, FieldValue::Selected(1)),
        (4, FieldValue::Checked(true)),
        (5, FieldValue::Selected(1)),
        (7, FieldValue::Text("Line one\nLine two".to_owned())),
    ] {
        let previous = session.info().fields;
        let edited = session.set_field(fields[index].id, value).unwrap().fields;
        assert_ne!(edited, previous);
        assert_eq!(session.undo().unwrap().fields, previous);
        assert_eq!(session.redo().unwrap().fields, edited);
    }
    assert!(matches!(
        session.set_field(fields[6].id, FieldValue::Text("Invalid".to_owned())),
        Err(PdfError::ReadOnlyFormField)
    ));
    let filled = session.save(output.clone()).unwrap();
    let reopened = block_on(DocumentSession::open(engine, output, None)).unwrap();
    assert_eq!(reopened.info().fields, filled.fields);
    assert!(session.flatten_forms().unwrap().fields.is_empty());
    let restored = session.undo().unwrap();
    assert_eq!(restored.fields, filled.fields);
    assert!(!restored.document.dirty);
}

#[test]
fn rotated_widget_coordinates_match_rendered_page() {
    let _pdfium_guard = lock_pdfium();
    let engine = test_engine();
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test-files/form-sample.pdf");
    let session = block_on(DocumentSession::open(engine.clone(), fixture, None)).unwrap();
    let original = session.info();
    let page = original.document.id;
    let baseline = block_on(engine.render_page(page, 0, 1.0)).unwrap();
    let rotated = session
        .apply(PageEdit::Rotate {
            pages: vec![0],
            degrees: 90,
        })
        .unwrap();
    let frame = rotated.fields[0].bounds;
    let source = original.fields[0].bounds;
    assert_eq!(frame.left, baseline.height as f32 - source.bottom);
    assert_eq!(frame.top, source.left);
    let bitmap = block_on(engine.render_page(page, 0, 1.0)).unwrap();
    assert_eq!(
        (bitmap.width, bitmap.height),
        (baseline.height, baseline.width)
    );
    for image in [
        &bitmap,
        &block_on(engine.thumbnail(page, 0, baseline.height)).unwrap(),
    ] {
        assert!(has_non_white_pixel_in_rect(
            &image.pixels,
            image.width,
            frame.left as u32,
            frame.top as u32,
            frame.right as u32,
            frame.bottom as u32
        ));
    }
}

#[test]
fn form_fields_can_be_read_filled_and_reopened() {
    let _pdfium_guard = lock_pdfium();
    let directory = tempfile::tempdir().expect("temporary test directory should be created");
    let path = directory.path().join("form-sample.pdf");
    let fixture =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test-files/form-sample.pdf");
    std::fs::copy(fixture, &path).expect("generated form sample should be available");
    let engine = test_engine();
    let meta = block_on(engine.open(path.clone(), None)).expect("form fixture should open");
    let fields = block_on(engine.form_fields(meta.id)).expect("form widgets should enumerate");
    assert_eq!(fields.len(), 8, "{fields:#?}");
    assert_eq!(fields[0].name, "Name");
    assert_eq!(fields[0].kind, FormFieldKind::Text);
    assert_eq!(fields[0].value, "Initial");
    assert_eq!(fields[0].bounds.left, 72.0);
    assert_eq!(fields[0].bounds.top, 72.0);
    assert_eq!(fields[1].kind, FormFieldKind::Checkbox);
    assert!(!fields[1].checked);
    assert_eq!(fields[2].kind, FormFieldKind::ComboBox);
    assert_eq!(fields[2].options.len(), 3);
    assert_eq!(fields[3].kind, FormFieldKind::RadioButton);
    assert_eq!(fields[4].kind, FormFieldKind::RadioButton);
    assert_eq!(fields[5].kind, FormFieldKind::ListBox);
    assert_eq!(fields[5].value, "North", "{fields:#?}");
    assert!(fields[6].read_only);
    assert_eq!(fields[6].value, "Read only");
    assert!(fields[7].multiline);

    let meta = block_on(engine.set_field_value(
        meta.id,
        fields[0].id,
        FieldValue::Text("Sanson PDF".to_owned()),
    ))
    .expect("text field should update");
    assert!(meta.dirty);
    let meta = block_on(engine.set_field_value(meta.id, fields[1].id, FieldValue::Checked(true)))
        .expect("checkbox should update");
    assert!(matches!(
        block_on(engine.set_field_value(meta.id, fields[2].id, FieldValue::Selected(99))),
        Err(PdfError::InvalidFormValue)
    ));
    assert!(matches!(
        block_on(engine.set_field_value(
            meta.id,
            fields[1].id,
            FieldValue::Text("wrong type".to_owned())
        )),
        Err(PdfError::InvalidFormValue)
    ));
    assert!(matches!(
        block_on(engine.set_field_value(
            meta.id,
            fields[6].id,
            FieldValue::Text("Changed".to_owned())
        )),
        Err(PdfError::ReadOnlyFormField)
    ));
    let meta = block_on(engine.set_field_value(meta.id, fields[2].id, FieldValue::Selected(1)))
        .expect("combo box selection should update");
    let meta = block_on(engine.set_field_value(
        meta.id,
        fields[7].id,
        FieldValue::Text("Live form sample".to_owned()),
    ))
    .expect("multiline text field should update");
    let meta = block_on(engine.set_field_value(meta.id, fields[4].id, FieldValue::Checked(true)))
        .expect("radio button should update");
    let meta = block_on(engine.set_field_value(meta.id, fields[5].id, FieldValue::Selected(1)))
        .expect("nested combo box selection should update");
    block_on(engine.save(meta.id, path.clone())).expect("filled form should save");

    let reopened = block_on(engine.open(path, None)).expect("filled PDF should reopen");
    let fields = block_on(engine.form_fields(reopened.id)).expect("saved fields should enumerate");
    assert_eq!(fields[0].value, "Sanson PDF");
    assert!(fields[1].checked);
    assert_eq!(fields[2].value, "Green");
    assert!(!fields[3].checked);
    assert!(fields[4].checked);
    assert_eq!(fields[5].value, "South", "{fields:#?}");
    assert_eq!(fields[7].value, "Live form sample");
    let rendered =
        block_on(engine.render_page(reopened.id, 0, 1.0)).expect("saved form page should render");
    assert!(rendered.width > 0);
    assert!(rendered.height > 0);
    for id in [meta.id, reopened.id] {
        block_on(engine.close(id)).expect("form document should close");
    }
}

#[test]
fn flattening_forms_removes_widgets_and_preserves_visible_content() {
    let _pdfium_guard = lock_pdfium();
    let directory = tempfile::tempdir().expect("temporary test directory should be created");
    let fixture =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test-files/form-sample.pdf");
    let output = directory.path().join("flattened.pdf");
    let engine = test_engine();
    let meta = block_on(engine.open(fixture, None)).expect("form sample should open");
    let flattened = block_on(engine.flatten_forms(meta.id)).expect("form should flatten");
    assert!(flattened.dirty);
    assert!(
        block_on(engine.form_fields(meta.id))
            .expect("flattened fields should enumerate")
            .is_empty()
    );
    block_on(engine.save(meta.id, output.clone())).expect("flattened file should save");
    let reopened = block_on(engine.open(output, None)).expect("flattened file should reopen");
    assert!(
        block_on(engine.form_fields(reopened.id))
            .expect("flattened fields should remain absent")
            .is_empty()
    );
    let rendered =
        block_on(engine.render_page(reopened.id, 0, 1.0)).expect("flattened page should render");
    assert!(rendered.width > 0);
    assert!(rendered.height > 0);
    assert!(
        rendered
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[0] < 245 || pixel[1] < 245 || pixel[2] < 245),
        "flattened page should retain visible page/form content"
    );
    for id in [meta.id, reopened.id] {
        block_on(engine.close(id)).expect("flattened document should close");
    }
}

#[test]
fn signature_session_undo_redo_preserves_upright_ink_on_rotated_page() {
    let _guard = lock_pdfium();
    let engine = test_engine();
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("original.pdf");
    let output = dir.path().join("signed.pdf");
    write_test_pdf(&input, &[(612, 792)]);
    let session = block_on(DocumentSession::open(engine.clone(), input, None)).unwrap();
    let rotated = session
        .apply(PageEdit::Rotate {
            pages: vec![0],
            degrees: 90,
        })
        .unwrap();
    let id = rotated.document.id;
    let before = block_on(engine.render_page(id, 0, 1.0)).unwrap();
    let mut image = RgbaImage::new(40, 20);
    for y in 0..10 {
        for x in 0..20 {
            image.put_pixel(x, y, Rgba([10, 10, 10, 255]));
        }
    }
    let png = encode_image(DynamicImage::ImageRgba8(image), ImageFormat::Png);
    let placed = session
        .place_signature(
            0,
            png,
            UiRect {
                left: 300.0,
                top: 300.0,
                right: 380.0,
                bottom: 340.0,
            },
        )
        .unwrap();
    assert_eq!(placed.undo_label, Some("Place Signature"));
    let signed = block_on(engine.render_page(id, 0, 1.0)).unwrap();
    let pixel =
        |bitmap: &sanson_core::Bitmap, x, y| bitmap.pixels[((y * bitmap.width + x) * 4) as usize];
    assert!(pixel(&signed, 312, 312) < 40);
    assert_eq!(pixel(&signed, 368, 328), pixel(&before, 368, 328));
    session.undo().unwrap();
    assert_eq!(
        block_on(engine.render_page(id, 0, 1.0)).unwrap().pixels,
        before.pixels
    );
    session.redo().unwrap();
    session.save(output.clone()).unwrap();
    let reopened = block_on(DocumentSession::open(engine.clone(), output, None)).unwrap();
    let rendered = block_on(engine.render_page(reopened.info().document.id, 0, 1.0)).unwrap();
    assert_eq!(rendered.pixels, signed.pixels);
}

#[test]
fn signature_images_are_embedded_saved_and_rendered_in_visible_coordinates() {
    let _pdfium_guard = lock_pdfium();
    let directory = tempfile::tempdir().expect("temporary test directory should be created");
    let source_path = directory.path().join("signature-source.pdf");
    let output_path = directory.path().join("signature-output.pdf");
    write_test_pdf(&source_path, &[(612, 792)]);
    let mut png = RgbaImage::from_pixel(32, 32, Rgba([0, 0, 0, 0]));
    for offset in 0..32 {
        png.put_pixel(offset, 15, Rgba([35, 70, 140, 255]));
    }
    for offset in 4..9 {
        png.put_pixel(15, offset, Rgba([35, 70, 140, 255]));
    }
    let png = encode_image(DynamicImage::ImageRgba8(png), ImageFormat::Png);
    let mut jpeg_image = RgbaImage::from_pixel(32, 32, Rgba([248, 248, 248, 255]));
    for offset in 0..32 {
        jpeg_image.put_pixel(offset, 15, Rgba([20, 30, 40, 255]));
    }
    let jpeg = encode_image(DynamicImage::ImageRgba8(jpeg_image), ImageFormat::Jpeg);

    let engine = test_engine();
    let meta = block_on(engine.open(source_path, None)).expect("signature source should open");
    let meta = block_on(engine.place_image(
        meta.id,
        0,
        png,
        UiRect {
            left: 300.0,
            top: 300.0,
            right: 360.0,
            bottom: 360.0,
        },
    ))
    .expect("PNG signature should be placed");
    assert!(meta.dirty);
    let meta = block_on(engine.place_image(
        meta.id,
        0,
        jpeg,
        UiRect {
            left: 380.0,
            top: 300.0,
            right: 440.0,
            bottom: 360.0,
        },
    ))
    .expect("JPEG signature should be placed");
    assert!(meta.dirty);
    assert!(matches!(
        block_on(engine.place_image(
            meta.id,
            0,
            vec![1, 2, 3],
            UiRect {
                left: 10.0,
                top: 10.0,
                right: 20.0,
                bottom: 20.0,
            }
        )),
        Err(PdfError::InvalidImage)
    ));
    assert!(matches!(
        block_on(engine.place_image(
            meta.id,
            0,
            vec![],
            UiRect {
                left: 600.0,
                top: 780.0,
                right: 620.0,
                bottom: 800.0,
            }
        )),
        Err(PdfError::InvalidImage)
    ));

    block_on(engine.save(meta.id, output_path.clone())).expect("signed copy should save");
    let saved_bytes = std::fs::read(&output_path).expect("saved PDF should be readable");
    assert!(!saved_bytes.is_empty(), "saved PDF should not be empty");
    let reopened = block_on(engine.open(output_path, None)).expect("saved PDF should reopen");
    let bitmap = block_on(engine.render_page(reopened.id, 0, 1.0))
        .expect("signature page should render after reopening");
    assert!(has_non_white_pixel_in_rect(
        &bitmap.pixels,
        bitmap.width,
        305,
        305,
        350,
        355
    ));
    assert!(has_non_white_pixel_in_rect(
        &bitmap.pixels,
        bitmap.width,
        385,
        305,
        430,
        355
    ));
    block_on(engine.close(meta.id)).expect("signature source document should close");
    block_on(engine.close(reopened.id)).expect("signature output should close");
}

#[test]
fn split_and_image_conversion_tools_round_trip_pdf_pages() {
    let _pdfium_guard = lock_pdfium();
    let directory = tempfile::tempdir().expect("temporary test directory should be created");
    let source_path = directory.path().join("tool-source.pdf");
    let split_directory = directory.path().join("split");
    let rendered_directory = directory.path().join("rendered");
    let images_pdf = directory.path().join("images.pdf");
    write_test_pdf(&source_path, &[(612, 792); 4]);

    let split_paths = split_pdf(&source_path, &split_directory, SplitMode::PagesPerFile(2))
        .expect("PDF should split into two-page groups");
    assert_eq!(split_paths.len(), 2);
    for path in &split_paths {
        let chunk = lopdf::Document::load(path).expect("split PDF should be parseable");
        assert_eq!(chunk.get_pages().len(), 2);
    }

    let engine = test_engine();
    let rendered = block_on(pdf_to_images(
        &engine,
        &source_path,
        &rendered_directory,
        300.0,
        PdfImageFormat::Png,
        None,
    ))
    .expect("PDF pages should render to image files");
    assert_eq!(rendered.len(), 4);
    let first_page = image::open(&rendered[0]).expect("rendered page image should decode");
    assert_eq!(first_page.width(), 2550);
    assert_eq!(first_page.height(), 3300);

    let first_image_path = directory.path().join("first.png");
    let second_image_path = directory.path().join("second.jpg");
    let first_image = RgbaImage::from_pixel(80, 40, Rgba([210, 30, 40, 255]));
    let second_image = RgbaImage::from_pixel(40, 80, Rgba([20, 70, 210, 255]));
    std::fs::write(
        &first_image_path,
        encode_image(DynamicImage::ImageRgba8(first_image), ImageFormat::Png),
    )
    .expect("PNG fixture should be written");
    std::fs::write(
        &second_image_path,
        encode_image(DynamicImage::ImageRgba8(second_image), ImageFormat::Jpeg),
    )
    .expect("JPEG fixture should be written");
    images_to_pdf(
        &[first_image_path, second_image_path],
        &images_pdf,
        ImagesToPdfOptions {
            dpi: 72.0,
            page_fit: PageFit::Letter,
        },
    )
    .expect("image files should convert to a letter-sized PDF");

    let meta = block_on(engine.open(images_pdf, None)).expect("image PDF should open");
    assert_eq!(meta.page_count, 2);
    assert_eq!(meta.page_sizes[0].width_pt, 612.0);
    assert_eq!(meta.page_sizes[0].height_pt, 792.0);
    let bitmap =
        block_on(engine.render_page(meta.id, 0, 0.5)).expect("converted page should render");
    assert!(has_non_white_pixel_in_rect(
        &bitmap.pixels,
        bitmap.width,
        100,
        100,
        250,
        250,
    ));
    block_on(engine.close(meta.id)).expect("image PDF should close");
}

#[test]
fn protection_uses_aes_256_revision_6_and_unlocks_only_with_the_password() {
    let _pdfium_guard = lock_pdfium();
    let directory = tempfile::tempdir().expect("temporary test directory should be created");
    let source_path = directory.path().join("security-source.pdf");
    let protected_path = directory.path().join("protected.pdf");
    let unlocked_path = directory.path().join("unlocked.pdf");
    let staged_protected_path = directory.path().join("staged-protected.pdf");
    let staged_unlocked_path = directory.path().join("staged-unlocked.pdf");
    write_test_pdf(&source_path, &[(612, 792)]);

    protect_pdf(
        &source_path,
        &protected_path,
        ProtectOptions {
            user_password: "sanson-test-password",
            owner_password: Some("owner-test-password"),
            permissions: ProtectPermissions {
                allow_print: false,
                allow_high_quality_print: false,
                allow_modify: false,
                allow_copy: false,
                allow_annotations: false,
                allow_form_filling: false,
                allow_assembly: false,
            },
        },
    )
    .expect("source PDF should be protected with AES-256");

    let protected_bytes = std::fs::read(&protected_path).expect("protected PDF should be readable");
    assert!(
        String::from_utf8_lossy(&protected_bytes).contains("/AESV3"),
        "AES-256 crypt filter should be encoded"
    );
    let decrypted = lopdf::Document::load_mem_with_options(
        &protected_bytes,
        lopdf::LoadOptions::with_password("sanson-test-password"),
    )
    .expect("user password should decrypt R6 document");
    assert_eq!(
        decrypted
            .encryption_state
            .as_ref()
            .map(lopdf::EncryptionState::revision),
        Some(6),
        "the security handler should use revision 6"
    );
    assert!(
        unlock_pdf(&protected_path, &unlocked_path, "incorrect-password").is_err(),
        "wrong passwords should not unlock the PDF"
    );
    unlock_pdf(&protected_path, &unlocked_path, "sanson-test-password")
        .expect("correct password should unlock the PDF");

    let engine = test_engine();
    let protected = block_on(engine.open(protected_path, Some("sanson-test-password".to_owned())))
        .expect("PDFium should open AES-256 R6 output");
    assert!(protected.encrypted);
    block_on(engine.save(protected.id, staged_protected_path.clone()))
        .expect("the opened protected PDF should stage to a temporary copy");
    let staged_bytes =
        std::fs::read(&staged_protected_path).expect("staged PDF should be readable");
    assert!(
        String::from_utf8_lossy(&staged_bytes).contains("/AESV3"),
        "staging a protected PDF should preserve its encryption"
    );
    unlock_pdf(
        &staged_protected_path,
        &staged_unlocked_path,
        "sanson-test-password",
    )
    .expect("staged protected PDF should unlock with the same password");
    let staged_unlocked = block_on(engine.open(staged_unlocked_path, None))
        .expect("staged unlocked output should no longer need a password");
    let unlocked = block_on(engine.open(unlocked_path, None))
        .expect("unlocked output should no longer need a password");
    assert!(!unlocked.encrypted);
    assert!(!staged_unlocked.encrypted);
    block_on(engine.close(protected.id)).expect("protected PDF should close");
    block_on(engine.close(staged_unlocked.id)).expect("staged unlocked PDF should close");
    block_on(engine.close(unlocked.id)).expect("unlocked PDF should close");
}

#[test]
fn page_numbers_support_both_left_corners() {
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("input.pdf");
    let output = directory.path().join("output.pdf");
    write_test_pdf(&input, &[(612, 792)]);
    for (position, expected_y) in [
        (PageNumberPosition::TopLeft, 758.0),
        (PageNumberPosition::BottomLeft, 24.0),
    ] {
        let options = PageNumberOptions {
            position,
            ..PageNumberOptions::default()
        };
        add_page_numbers(&input, &output, &options).unwrap();
        let pdf = lopdf::Document::load(&output).unwrap();
        let content = pdf
            .get_and_decode_page_content(pdf.get_pages()[&1])
            .unwrap();
        let matrix = content
            .operations
            .iter()
            .find(|op| op.operator == "Tm")
            .unwrap();
        assert_eq!(matrix.operands[4].as_float().unwrap(), 24.0);
        assert_eq!(matrix.operands[5].as_float().unwrap(), expected_y);
    }
}

#[test]
fn layout_tools_number_watermark_and_crop_rotated_pages() {
    let _pdfium_guard = lock_pdfium();
    let directory = tempfile::tempdir().expect("temporary test directory should be created");
    let source_path = directory.path().join("layout-source.pdf");
    let numbered_path = directory.path().join("numbered.pdf");
    let watermarked_path = directory.path().join("watermarked.pdf");
    let cropped_path = directory.path().join("cropped.pdf");
    write_test_pdf(&source_path, &[(612, 792); 2]);

    let mut source =
        lopdf::Document::load(&source_path).expect("layout source should be parseable");
    let second_page = source
        .get_pages()
        .get(&2)
        .copied()
        .expect("second page should exist");
    let second_page_dictionary = source
        .get_object_mut(second_page)
        .and_then(lopdf::Object::as_dict_mut)
        .expect("second page should be a dictionary");
    second_page_dictionary.set("Rotate", lopdf::Object::Integer(90));
    second_page_dictionary.set(
        "CropBox",
        lopdf::Object::Array(vec![
            lopdf::Object::Integer(10),
            lopdf::Object::Integer(20),
            lopdf::Object::Integer(602),
            lopdf::Object::Integer(772),
        ]),
    );
    source
        .save(&source_path)
        .expect("rotated source fixture should save");

    add_page_numbers(
        &source_path,
        &numbered_path,
        &PageNumberOptions {
            format: "Page {page} / {total}".to_owned(),
            font_size: 12.0,
            margin: 24.0,
            position: PageNumberPosition::BottomRight,
        },
    )
    .expect("page numbers should be added to both pages");
    let numbered = lopdf::Document::load(&numbered_path).expect("numbered PDF should be parseable");
    let numbered_pages = numbered.get_pages();
    for (number, page_id) in numbered_pages {
        let page_content = numbered.get_page_content(page_id);
        let content = String::from_utf8_lossy(&page_content);
        assert!(content.contains(&format!("(Page {number} / 2) Tj")));
        assert!(content.contains("/SansonHelvetica"));
    }

    add_text_watermark(
        &numbered_path,
        &watermarked_path,
        &WatermarkOptions {
            text: "CONFIDENTIAL".to_owned(),
            font_size: 36.0,
            opacity: 0.25,
            rotation_degrees: -30.0,
        },
    )
    .expect("watermark should be added to numbered pages");
    let watermarked =
        lopdf::Document::load(&watermarked_path).expect("watermarked PDF should be parseable");
    let watermarked_pages = watermarked.get_pages();
    for page_id in watermarked_pages.values() {
        let page_content = watermarked.get_page_content(*page_id);
        let content = String::from_utf8_lossy(&page_content);
        assert!(content.contains("(CONFIDENTIAL) Tj"));
        assert!(content.contains("/SansonOpacity gs"));
        let resources = watermarked
            .get_dictionary(*page_id)
            .expect("page should have direct resources");
        let resources = resources
            .get(b"Resources")
            .expect("page should contain resources")
            .as_dict()
            .expect("resources should be a dictionary");
        let graphics = resources
            .get(b"ExtGState")
            .expect("watermark should include graphics state")
            .as_dict()
            .expect("graphics states should be a dictionary");
        let opacity = graphics
            .get(b"SansonOpacity")
            .expect("watermark graphics state should be named");
        let opacity = watermarked
            .get_object(
                opacity
                    .as_reference()
                    .expect("graphics state should be indirect"),
            )
            .expect("graphics state object should exist")
            .as_dict()
            .expect("graphics state object should be a dictionary");
        assert_eq!(
            opacity
                .get(b"ca")
                .expect("fill alpha should exist")
                .as_float()
                .unwrap(),
            0.25
        );
    }

    crop_pdf(
        &watermarked_path,
        &cropped_path,
        CropMargins {
            left: 12.0,
            top: 20.0,
            right: 30.0,
            bottom: 40.0,
        },
    )
    .expect("CropBox margins should be set for rotated and unrotated pages");
    let cropped = lopdf::Document::load(&cropped_path).expect("cropped PDF should be parseable");
    for (number, page_id) in cropped.get_pages() {
        let page = cropped
            .get_dictionary(page_id)
            .expect("cropped page should be a dictionary");
        let crop_box: Vec<f32> = page
            .get(b"CropBox")
            .expect("crop operation should add a CropBox")
            .as_array()
            .expect("CropBox should be an array")
            .iter()
            .map(|value| {
                value
                    .as_float()
                    .expect("CropBox coordinate should be numeric")
            })
            .collect();
        if number == 1 {
            assert_eq!(crop_box, [12.0, 40.0, 582.0, 772.0]);
        } else {
            assert_eq!(crop_box, [30.0, 32.0, 562.0, 742.0]);
        }
        let media_box = page
            .get(b"MediaBox")
            .expect("crop operation should preserve MediaBox")
            .as_array()
            .expect("MediaBox should be an array");
        assert_eq!(
            media_box[2]
                .as_float()
                .expect("MediaBox width should be numeric"),
            612.0
        );
    }

    let engine = test_engine();
    let meta = block_on(engine.open(cropped_path, None)).expect("cropped PDF should open");
    assert_eq!(meta.page_count, 2);
    let rotated_bitmap =
        block_on(engine.render_page(meta.id, 1, 0.5)).expect("rotated crop should render");
    assert_eq!((rotated_bitmap.width, rotated_bitmap.height), (355, 266));
    block_on(engine.close(meta.id)).expect("cropped PDF should close");
}

#[test]
fn repair_and_text_extraction_use_the_pdfium_worker() {
    let _pdfium_guard = lock_pdfium();
    let directory = tempfile::tempdir().expect("temporary test directory should be created");
    let source_path = directory.path().join("text-source.pdf");
    let repaired_path = directory.path().join("repaired.pdf");
    write_test_pdf(&source_path, &[(612, 792); 2]);
    let engine = test_engine();

    let plain = block_on(extract_text(&engine, &source_path, TextFormat::Plain, None))
        .expect("plain text should be extracted");
    assert!(plain.contains("Fixture page 1"));
    assert!(plain.contains("Fixture page 2"));
    assert!(plain.contains('\u{000c}'));

    let markdown = block_on(extract_text(
        &engine,
        &source_path,
        TextFormat::Markdown,
        None,
    ))
    .expect("Markdown text should be extracted");
    assert!(markdown.contains("Fixture page 1"));
    assert!(markdown.contains("\n\n---\n\n"));

    let report = block_on(repair_pdf(&engine, &source_path, &repaired_path, None))
        .expect("valid PDF should be resaved by PDFium");
    assert_eq!(report.page_count, 2);
    assert_eq!(report.method, RepairMethod::Pdfium);
    let repaired = block_on(engine.open(repaired_path, None))
        .expect("repaired PDF should open through PDFium");
    assert_eq!(repaired.page_count, 2);
    block_on(engine.close(repaired.id)).expect("repaired PDF should close");
}

fn write_test_pdf(path: &std::path::Path, page_sizes: &[(u32, u32)]) {
    use std::fmt::Write as _;

    let font_id = 3 + 2 * page_sizes.len();
    let kids = (0..page_sizes.len())
        .map(|index| format!("{} 0 R", 3 + 2 * index))
        .collect::<Vec<_>>()
        .join(" ");
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        format!(
            "<< /Type /Pages /Kids [{kids}] /Count {} >>",
            page_sizes.len()
        ),
    ];
    for (index, (width, height)) in page_sizes.iter().enumerate() {
        let page_id = 3 + 2 * index;
        let content_id = page_id + 1;
        let content = format!("BT /F1 18 Tf 72 720 Td (Fixture page {}) Tj ET", index + 1);
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width} {height}] /Resources << /Font << /F1 {font_id} 0 R >> >> /Contents {content_id} 0 R >>"
        ));
        objects.push(format!(
            "<< /Length {} >>\nstream\n{content}\nendstream",
            content.len()
        ));
    }
    objects.push("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned());

    let mut bytes = b"%PDF-1.4\n%Sanson operation fixture\n".to_vec();
    let mut offsets = Vec::with_capacity(objects.len());
    for (index, object) in objects.iter().enumerate() {
        offsets.push(bytes.len());
        bytes.extend_from_slice(format!("{} 0 obj\n{object}\nendobj\n", index + 1).as_bytes());
    }
    let xref_offset = bytes.len();
    let mut xref = format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for offset in offsets {
        let _ = writeln!(&mut xref, "{offset:010} 00000 n ");
    }
    let _ = write!(
        &mut xref,
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n",
        objects.len() + 1
    );
    bytes.extend_from_slice(xref.as_bytes());
    std::fs::write(path, bytes).expect("fixture PDF should be written");
}

fn encode_image(image: DynamicImage, format: ImageFormat) -> Vec<u8> {
    let mut output = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut output, format)
        .expect("signature fixture image should encode");
    output.into_inner()
}

fn has_non_white_pixel_in_rect(
    pixels: &[u8],
    width: u32,
    left: u32,
    top: u32,
    right: u32,
    bottom: u32,
) -> bool {
    (top..bottom).any(|y| {
        (left..right).any(|x| {
            let offset = ((y * width + x) * 4) as usize;
            pixels[offset] < 230 || pixels[offset + 1] < 230 || pixels[offset + 2] < 230
        })
    })
}
