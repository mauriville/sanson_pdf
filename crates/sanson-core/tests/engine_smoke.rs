use std::path::PathBuf;

use futures::executor::block_on;
use sanson_core::{Engine, PdfError};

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
