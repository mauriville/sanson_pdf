use std::path::PathBuf;

use futures::executor::block_on;
use sanson_core::{Engine, PdfError, parse_page_range};

#[test]
fn opens_and_renders_the_sample_pdf_on_the_worker() {
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("test-files")
        .join("sample.pdf");

    let engine = Engine::start().expect("PDFium should be installed for this smoke test");
    let meta = block_on(engine.open(workspace, None)).expect("sample PDF should open");
    assert_eq!(meta.page_count, 1);
    assert_eq!(meta.page_sizes[0].width_pt, 612.0);
    assert_eq!(meta.page_sizes[0].height_pt, 792.0);
    assert!(!meta.encrypted);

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

    let engine = Engine::start().expect("PDFium should be installed for this smoke test");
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
