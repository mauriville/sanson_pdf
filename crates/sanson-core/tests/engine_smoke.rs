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

    block_on(engine.close(meta.id)).expect("document should close");
    assert!(matches!(
        block_on(engine.render_page(meta.id, 0, 0.5)),
        Err(PdfError::UnknownDocument(_))
    ));
}
