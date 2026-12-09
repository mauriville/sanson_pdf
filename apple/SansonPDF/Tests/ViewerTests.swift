import AppKit
import SansonCore
import XCTest
@testable import SansonPDF

final class ViewerTests: XCTestCase {
    @MainActor
    func testSignaturePlacementChangesRenderedPageAndCanBeUndone() async throws {
        let model = ViewerModel(source: fixture(named: "sample.pdf"))
        model.open()
        defer { model.close() }
        try await waitForOpen(model)
        let beforeImage = try await model.render(0, options: .page(scale: 1))
        let before = try XCTUnwrap(beforeImage?.dataProvider?.data) as Data
        let context = try XCTUnwrap(CGContext(
            data: nil, width: 30, height: 10, bitsPerComponent: 8, bytesPerRow: 0,
            space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        ))
        context.setFillColor(NSColor.black.cgColor)
        context.fill(CGRect(x: 0, y: 0, width: 30, height: 10))
        let bitmap = NSBitmapImageRep(cgImage: try XCTUnwrap(context.makeImage()))
        let png = try XCTUnwrap(bitmap.representation(using: .png, properties: [:]))
        let signature = SavedSignature(id: URL(fileURLWithPath: "/signature.png"),
                                       png: png, image: try XCTUnwrap(NSImage(data: png)))
        model.beginSignature(signature)
        XCTAssertNotNil(model.signaturePlacement)
        await model.placeSignature()
        await model.editTask?.value
        XCTAssertNil(model.actionError)
        XCTAssertEqual(model.state?.undoLabel, "Place Signature")
        let afterImage = try await model.render(0, options: .page(scale: 1))
        XCTAssertNotEqual(try XCTUnwrap(afterImage?.dataProvider?.data) as Data, before)
        model.historyChange(redo: false)
        await model.editTask?.value
        let undoneImage = try await model.render(0, options: .page(scale: 1))
        XCTAssertEqual(try XCTUnwrap(undoneImage?.dataProvider?.data) as Data, before)
    }

    @MainActor
    func testLaunchWithoutDocumentAndDockReopenShowPDFPicker() throws {
        let app = NSApplication.shared
        let delegate = try XCTUnwrap(app.delegate as? AppDelegate)
        let panel = try XCTUnwrap(app.windows.compactMap { $0 as? NSOpenPanel }.first { $0.isVisible })
        defer { panel.cancel(nil) }
        XCTAssertEqual(panel.allowedContentTypes, [.pdf])
        XCTAssertFalse(delegate.applicationShouldHandleReopen(app, hasVisibleWindows: false))
        XCTAssertEqual(app.windows.filter { $0 is NSOpenPanel && $0.isVisible }.count, 1)
    }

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
        let fixture = fixture(named: "multipage-220.pdf")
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

    @MainActor
    func testPageEditUndoAndSafeSaveOverOpenFile() async throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: directory) }
        let url = directory.appendingPathComponent("working.pdf")
        try FileManager.default.copyItem(at: fixture(named: "sample.pdf"), to: url)

        let controller = NSDocumentController.shared
        let type = try controller.typeForContents(of: url)
        let document = try controller.makeDocument(withContentsOf: url, ofType: type)
        defer { document.close() }
        document.makeWindowControllers()
        let window = try XCTUnwrap(document.windowControllers.first?.window as? ViewerWindow)
        let model = window.model
        try await waitForOpen(model)
        let original = try XCTUnwrap(model.info?.pageSizes.first)

        window.rotateRight(nil)
        await model.editTask?.value
        XCTAssertNil(model.actionError)
        XCTAssertTrue(document.isDocumentEdited)
        XCTAssertEqual(model.info?.pageSizes.first?.widthPt, original.heightPt)
        XCTAssertEqual(document.undoManager?.undoActionName, "Rotate Pages")
        window.undoPageEdit(nil)
        await model.editTask?.value
        XCTAssertFalse(document.isDocumentEdited)
        XCTAssertEqual(model.info?.pageSizes.first, original)
        window.redoPageEdit(nil)
        await model.editTask?.value
        XCTAssertTrue(document.isDocumentEdited)

        try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<Void, Error>) in
            document.save(to: url, ofType: type, for: .saveOperation) { error in
                if let error { continuation.resume(throwing: error) }
                else { continuation.resume() }
            }
        }
        XCTAssertFalse(document.isDocumentEdited)
        XCTAssertEqual(model.info?.dirty, false)
        window.undoPageEdit(nil)
        await model.editTask?.value
        XCTAssertTrue(document.isDocumentEdited)
        window.redoPageEdit(nil)
        await model.editTask?.value
        XCTAssertFalse(document.isDocumentEdited)

        let reopened = try controller.makeDocument(withContentsOf: url, ofType: type)
        defer { reopened.close() }
        reopened.makeWindowControllers()
        let reopenedWindow = try XCTUnwrap(reopened.windowControllers.first?.window as? ViewerWindow)
        try await waitForOpen(reopenedWindow.model)
        XCTAssertEqual(reopenedWindow.model.info?.pageSizes.first?.widthPt, original.heightPt)
    }

    @MainActor
    func testSavingCommitsTheFocusedFormFieldAndPreservesChoices() async throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: directory) }
        let url = directory.appendingPathComponent("form.pdf")
        try FileManager.default.copyItem(at: fixture(named: "form-sample.pdf"), to: url)

        let controller = NSDocumentController.shared
        let type = try controller.typeForContents(of: url)
        let document = try controller.makeDocument(withContentsOf: url, ofType: type)
        defer { document.close() }
        document.makeWindowControllers()
        let window = try XCTUnwrap(document.windowControllers.first?.window as? ViewerWindow)
        let model = window.model
        try await waitForOpen(model)
        let original = model.fields
        XCTAssertGreaterThanOrEqual(original.count, 3)
        model.submitField(original[1].id, value: .checked(value: true))
        model.submitField(original[2].id, value: .selected(index: 1))
        await model.editTask?.value
        XCTAssertTrue(model.fields[1].checked)
        XCTAssertEqual(model.fields[2].value, "Green")
        window.undoPageEdit(nil)
        await model.editTask?.value
        XCTAssertEqual(model.fields[2].value, original[2].value)
        window.redoPageEdit(nil)
        await model.editTask?.value
        XCTAssertEqual(model.fields[2].value, "Green")

        let scroll = PageScrollView(model: model, document: try XCTUnwrap(model.info))
        window.contentView = scroll
        window.makeKeyAndOrderFront(nil)
        scroll.layoutSubtreeIfNeeded()
        XCTAssertTrue(scroll.focusFormField(original[0]))
        XCTAssertTrue(scroll.moveFieldFocus(backwards: false))
        XCTAssertTrue(window.firstResponder is NSButton)
        XCTAssertTrue(scroll.moveFieldFocus(backwards: true))
        let editor = try XCTUnwrap(window.firstResponder as? NSTextView)
        editor.string = "Saved from the field editor"
        editor.didChangeText()

        try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<Void, Error>) in
            document.save(to: url, ofType: type, for: .saveOperation) { error in
                if let error { continuation.resume(throwing: error) }
                else { continuation.resume() }
            }
        }
        XCTAssertNil(model.actionError)
        XCTAssertFalse(document.isDocumentEdited)
        let reopened = try controller.makeDocument(withContentsOf: url, ofType: type)
        defer { reopened.close() }
        reopened.makeWindowControllers()
        let reopenedWindow = try XCTUnwrap(reopened.windowControllers.first?.window as? ViewerWindow)
        try await waitForOpen(reopenedWindow.model)
        let fields = reopenedWindow.model.fields
        XCTAssertEqual(fields[0].value, "Saved from the field editor")
        XCTAssertTrue(fields[1].checked)
        XCTAssertEqual(fields[2].value, "Green")
    }

    @MainActor
    private func waitForOpen(_ model: ViewerModel) async throws {
        let deadline = ContinuousClock.now + .seconds(5)
        while model.loading && ContinuousClock.now < deadline {
            try await Task.sleep(for: .milliseconds(20))
        }
        XCTAssertNotNil(model.info, model.error ?? "")
    }

    private func fixture(named name: String) -> URL {
        URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .appendingPathComponent("test-files")
            .appendingPathComponent(name)
    }
}
