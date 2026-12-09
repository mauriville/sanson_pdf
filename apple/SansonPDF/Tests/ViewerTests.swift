import AppKit
import SansonCore
import XCTest
@testable import SansonPDF

final class ViewerTests: XCTestCase {
    @MainActor
    func testAppearanceTabShortcutsAndApplyAction() async throws {
        let model = ViewerModel(source: fixture(named: "sample.pdf"))
        model.open()
        defer { model.close() }
        try await waitForOpen(model)
        let window = ViewerWindow(model: model)
        let cases: [(ToolsInspector.Tool, UInt16, PdfTool, String)] = [
            (.watermark, 18, .watermark(text: "COPY", fontSize: 48, opacity: 0.4, angle: -45), "Add Watermark"),
            (.numbers, 19, .pageNumbers(format: "{page}", start: 1, fontSize: 12, margin: 24, position: .topLeft), "Add Page Numbers"),
            (.crop, 20, .crop(left: 10, top: 10, right: 10, bottom: 10, page: 0), "Crop Pages"),
        ]
        for (index, item) in cases.enumerated() {
            model.showTools = true
            let number = String(index + 1)
            let key = try XCTUnwrap(NSEvent.keyEvent(with: .keyDown, location: .zero,
                modifierFlags: .command, timestamp: 0, windowNumber: window.windowNumber,
                context: nil, characters: number, charactersIgnoringModifiers: number,
                isARepeat: false, keyCode: item.1))
            window.sendEvent(key)
            XCTAssertEqual(model.appearanceTab, item.0)
            // Both the inspector footer and the canvas capsule use this action.
            model.layoutPreview = item.2
            model.canApplyAppearance = true
            model.appearanceApplied = false
            model.applyAppearancePreview()
            let deadline = ContinuousClock.now + .seconds(5)
            while !model.appearanceApplied && model.actionError == nil && ContinuousClock.now < deadline {
                try await Task.sleep(for: .milliseconds(20))
            }
            XCTAssertNil(model.actionError)
            XCTAssertTrue(model.appearanceApplied)
            XCTAssertFalse(model.showTools)
            XCTAssertEqual(model.state?.undoLabel, item.3)
        }
    }

    @MainActor
    func testAppearanceToolsApplyUndoAndSave() async throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let model = ViewerModel(source: fixture(named: "sample.pdf"))
        model.open()
        defer { model.close() }
        try await waitForOpen(model)
        let session = try XCTUnwrap(model.session)
        let original = session.info()
        let before = try await model.render(0, options: .page(scale: 0.5))
        let beforePixels = try XCTUnwrap(before?.dataProvider?.data) as Data
        let edits: [(PdfTool, String)] = [
            (.watermark(text: "DRAFT", fontSize: 48, opacity: 0.5, angle: -25), "Add Watermark"),
            (.pageNumbers(format: "{page}", start: 7, fontSize: 14, margin: 24, position: .bottomCenter), "Add Page Numbers"),
            (.crop(left: 12, top: 12, right: 12, bottom: 12, page: 0), "Crop Pages"),
        ]
        for (index, item) in edits.enumerated() {
            let updated = try session.applyLayoutTool(tool: item.0)
            XCTAssertEqual(updated.undoLabel, item.1)
            XCTAssertTrue(updated.document.dirty)
            let after = try await model.render(0, options: .page(scale: 0.5))
            XCTAssertNotEqual(try XCTUnwrap(after?.dataProvider?.data) as Data, beforePixels)
            if index == 2 {
                XCTAssertEqual(updated.document.pageSizes[0].widthPt, original.document.pageSizes[0].widthPt - 24)
            }
            let path = folder.appendingPathComponent("\(index).pdf")
            _ = try session.writeCopy(path: path.path)
            let reopened = ViewerModel(source: path)
            reopened.open()
            try await waitForOpen(reopened)
            let saved = try await reopened.render(0, options: .page(scale: 0.5))
            XCTAssertEqual(try XCTUnwrap(saved?.dataProvider?.data) as Data, try XCTUnwrap(after?.dataProvider?.data) as Data)
            reopened.close()
            XCTAssertFalse(try session.undo().document.dirty)
            let undone = try await model.render(0, options: .page(scale: 0.5))
            XCTAssertEqual(try XCTUnwrap(undone?.dataProvider?.data) as Data, beforePixels)
        }
    }

    @MainActor
    func testReopenRestoresPageAndZoom() async throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: directory) }
        let url = directory.appendingPathComponent("restore.pdf")
        try FileManager.default.copyItem(at: fixture(named: "multipage-220.pdf"), to: url)
        let model = ViewerModel(source: url)
        model.open()
        try await waitForOpen(model)
        model.currentPage = 80
        model.zoom = 1.4
        model.close()

        let reopened = ViewerModel(source: url)
        reopened.open()
        defer { reopened.close() }
        try await waitForOpen(reopened)
        let scroll = PageScrollView(model: reopened, document: try XCTUnwrap(reopened.info))
        scroll.frame.size = CGSize(width: 640, height: 480)
        scroll.layoutSubtreeIfNeeded()
        await Task.yield()
        XCTAssertEqual(reopened.currentPage, 80)
        XCTAssertEqual(reopened.zoom, 1.4, accuracy: 0.01)
        scroll.cancelRenders()
    }

    @MainActor
    func testInspectorToolsExportCurrentSessionWithoutSavingOriginal() async throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let model = ViewerModel(source: fixture(named: "sample.pdf"))
        model.open()
        defer { model.close() }
        try await waitForOpen(model)
        let original = try XCTUnwrap(model.info?.pageSizes.first)
        model.apply(.rotate(pages: [0], degrees: 90))
        await model.editTask?.value
        let revision = model.revision

        func run(_ tool: PdfTool, _ filename: String) async throws -> URL {
            model.runTool(tool, source: nil, output: folder.appendingPathComponent(filename))
            let deadline = ContinuousClock.now + .seconds(10)
            while model.toolRunning && ContinuousClock.now < deadline {
                try await Task.sleep(for: .milliseconds(20))
            }
            XCTAssertNil(model.toolError)
            let path = try XCTUnwrap(model.toolResult?.paths.first)
            XCTAssertTrue(FileManager.default.fileExists(atPath: path))
            return URL(fileURLWithPath: path)
        }

        let encrypted = try await run(.protect(password: "fixture password", ownerPassword: nil,
            permissions: Permissions(print: true, copy: true, modify: true, annotate: true,
                                     fillForms: true, assemble: true)), "protected.pdf")
        let split = try await run(.split(pagesPerFile: 1, ranges: "1"), "")
        XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: split.path).count, 1)
        let text = try await run(.exportText(markdown: true), "export.md")
        XCTAssertFalse(try String(contentsOf: text, encoding: .utf8).isEmpty)
        _ = try await run(.exportText(markdown: false), "export.txt")
        _ = try await run(.copyPdf, "copy.pdf")
        _ = try await run(.pageNumbers(format: "{page}", start: 5, fontSize: 12, margin: 20, position: .bottomRight), "numbered.pdf")
        _ = try await run(.watermark(text: "DRAFT", fontSize: 20, opacity: 0.3, angle: -20), "watermarked.pdf")
        _ = try await run(.crop(left: 10, top: 10, right: 10, bottom: 10, page: nil), "cropped.pdf")
        _ = try await run(.repair, "repaired.pdf")
        let rendered = try await run(.exportImages(dpi: 72, jpeg: false), "")
        let image = try XCTUnwrap(FileManager.default.contentsOfDirectory(at: rendered, includingPropertiesForKeys: nil).first)
        let jpeg = try await run(.exportImages(dpi: 72, jpeg: true), "")
        XCTAssertEqual(try FileManager.default.contentsOfDirectory(at: jpeg, includingPropertiesForKeys: nil).first?.pathExtension, "jpg")
        _ = try await run(.createPdf(images: [image.path], dpi: 72, fit: .a4), "images.pdf")
        XCTAssertEqual(model.revision, revision)
        XCTAssertTrue(model.info?.dirty == true)

        let lockedDocument = ViewerModel(source: encrypted)
        lockedDocument.open(password: "fixture password")
        defer { lockedDocument.close() }
        try await waitForOpen(lockedDocument)
        XCTAssertTrue(lockedDocument.info?.encrypted == true)
        XCTAssertEqual(lockedDocument.info?.pageSizes.first?.widthPt, original.heightPt)
        let output = folder.appendingPathComponent("unlocked.pdf")
        lockedDocument.runTool(.unlock(password: "fixture password"), source: nil, output: output)
        let deadline = ContinuousClock.now + .seconds(10)
        while lockedDocument.toolRunning && ContinuousClock.now < deadline {
            try await Task.sleep(for: .milliseconds(20))
        }
        XCTAssertNil(lockedDocument.toolError)
        XCTAssertTrue(FileManager.default.fileExists(atPath: output.path))
    }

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
    func testDismissingFormEditErrorAllowsLaterEditsAndSave() async throws {
        let model = ViewerModel(source: fixture(named: "form-sample.pdf"))
        model.open()
        defer { model.close() }
        try await waitForOpen(model)

        model.submitField(
            FieldId(pageIndex: UInt32.max, annotationIndex: 0),
            value: .text(value: "invalid")
        )
        await model.editTask?.value
        XCTAssertNotNil(model.actionError)
        let blockedByFailure = await model.settleFormEdits()
        XCTAssertFalse(blockedByFailure)

        model.dismissActionError()
        let canProceed = await model.settleFormEdits()
        XCTAssertTrue(canProceed)

        let name = try XCTUnwrap(model.fields.first { $0.name == "Name" })
        model.submitField(name.id, value: .text(value: "Recovered"))
        await model.editTask?.value
        XCTAssertNil(model.actionError)
        XCTAssertEqual(model.fields.first { $0.id == name.id }?.value, "Recovered")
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
