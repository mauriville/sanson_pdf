import AppKit
import SansonCore
import XCTest
@testable import SansonPDF

final class ViewerTests: XCTestCase {
    func testBitmapUsesBGRAColorOrder() throws {
        let bitmap = PageBitmap(width: 1, height: 1, pixels: Data([10, 20, 240, 255]))
        let image = try XCTUnwrap(makePageImage(bitmap))
        let context = try XCTUnwrap(CGContext(
            data: nil, width: 1, height: 1, bitsPerComponent: 8, bytesPerRow: 4,
            space: CGColorSpaceCreateDeviceRGB(),
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        ))
        context.draw(image, in: CGRect(x: 0, y: 0, width: 1, height: 1))
        let pixel = try XCTUnwrap(context.data).assumingMemoryBound(to: UInt8.self)
        XCTAssertEqual([pixel[0], pixel[1], pixel[2], pixel[3]], [240, 20, 10, 255])
    }

    @MainActor
    func testDocumentWindowOpensLongPDFThroughBundledEngine() async throws {
        let fixture = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .appendingPathComponent("test-files/multipage-220.pdf")
        let controller = NSDocumentController.shared
        let type = try controller.typeForContents(of: fixture)
        let document = try controller.makeDocument(withContentsOf: fixture, ofType: type)
        defer { document.close() }
        XCTAssertTrue(document is SansonDocument)
        document.makeWindowControllers()
        let window = try XCTUnwrap(document.windowControllers.first?.window as? ViewerWindow)
        let model = window.model
        let deadline = ContinuousClock.now + .seconds(5)
        while model.loading && ContinuousClock.now < deadline {
            try await Task.sleep(for: .milliseconds(20))
        }
        XCTAssertEqual(model.info?.pageCount, 220, model.error ?? "")
        let thumbnail = await model.loadThumbnail(for: 219)
        XCTAssertNotNil(thumbnail)
        let info = try XCTUnwrap(model.info)
        let scroll = PageScrollView(model: model, document: info)
        scroll.frame.size = CGSize(width: 600, height: 420)
        scroll.layoutSubtreeIfNeeded()
        scroll.perform(.page(219))
        await Task.yield()
        XCTAssertEqual(model.currentPage, 219)
        scroll.cancelRenders()
    }
}
