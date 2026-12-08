import Foundation
import SansonCore
import XCTest

final class EngineTests: XCTestCase {
    func testOpenRenderAndClose() async throws {
        let repository = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent() // SansonCoreTests
            .deletingLastPathComponent() // Tests
            .deletingLastPathComponent() // SansonCore
            .deletingLastPathComponent() // apple
            .deletingLastPathComponent() // repository root
        let fixture = repository.appendingPathComponent("test-files/sample.pdf")
        let pdfium = repository.appendingPathComponent("vendor/pdfium/mac-universal/libpdfium.dylib")

        let engine = try PdfEngine(pdfiumLibrary: pdfium.path)
        let document = try await engine.open(path: fixture.path, password: nil)
        XCTAssertGreaterThan(document.pageCount, 0)
        XCTAssertEqual(document.pageSizes.count, Int(document.pageCount))

        let request = engine.beginRender(doc: document.id, page: 0, options: .page(scale: 1))
        let rendered = try await request.render()
        let page = try XCTUnwrap(rendered)
        XCTAssertGreaterThan(page.width, 0)
        XCTAssertGreaterThan(page.height, 0)
        XCTAssertEqual(page.pixels.count, Int(page.width) * Int(page.height) * 4)

        let thumbnail = engine.beginRender(
            doc: document.id, page: 0, options: .thumbnail(maxPx: 128)
        )
        let renderedThumbnail = try await thumbnail.render()
        let preview = try XCTUnwrap(renderedThumbnail)
        XCTAssertLessThanOrEqual(max(preview.width, preview.height), 128)

        let cancelled = engine.beginRender(doc: document.id, page: 0, options: .page(scale: 2))
        cancelled.cancel()
        let cancelledBitmap = try await cancelled.render()
        XCTAssertNil(cancelledBitmap)

        let old = engine.beginRender(doc: document.id, page: 0, options: .page(scale: 1))
        let latest = engine.beginRender(doc: document.id, page: 0, options: .page(scale: 2))
        let supersededBitmap = try await old.render()
        XCTAssertNil(supersededBitmap)
        let latestBitmap = try await latest.render()
        XCTAssertNotNil(latestBitmap)

        try await engine.close(doc: document.id)
    }
}
