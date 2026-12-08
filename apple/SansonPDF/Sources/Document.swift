import AppKit
import SansonCore

@objc(SansonDocument)
final class SansonDocument: NSDocument {
    private var source: URL?
    private var model: ViewerModel?
    private var writtenContent: UInt64?

    override func read(from url: URL, ofType typeName: String) throws {
        // The Rust open is asynchronous. The document window presents progress and
        // handles password retries while AppKit manages the file URL and window.
        source = url
    }

    override func makeWindowControllers() {
        let viewer = ViewerModel(source: source)
        model = viewer
        viewer.didChange = { [weak self] dirty in
            guard let self, dirty != isDocumentEdited else { return }
            updateChangeCount(dirty ? .changeDone : .changeCleared)
        }
        undoManager = SessionUndoManager(model: viewer)
        let window = ViewerWindow(model: viewer)
        addWindowController(NSWindowController(window: window))
        viewer.open()
    }

    override nonisolated func write(to url: URL, ofType typeName: String) throws {
        try MainActor.assumeIsolated {
            guard let model, let session = model.session, model.canEdit else {
                throw CocoaError(.fileWriteNoPermission)
            }
            do {
                writtenContent = try session.writeCopy(path: url.path)
            } catch {
                throw NSError(domain: "SansonPDF.Save", code: 1, userInfo: [
                    NSLocalizedDescriptionKey: ViewerModel.message(for: error)
                ])
            }
        }
    }

    override nonisolated func writeSafely(
        to url: URL, ofType typeName: String, for saveOperation: NSDocument.SaveOperationType
    ) throws {
        defer { MainActor.assumeIsolated { writtenContent = nil } }
        try super.writeSafely(to: url, ofType: typeName, for: saveOperation)
        MainActor.assumeIsolated {
            if let content = writtenContent, saveOperation == .saveOperation || saveOperation == .saveAsOperation {
                model?.markSaved(content: content, at: url)
            }
        }
    }

    override func save(
        to url: URL, ofType typeName: String, for saveOperation: NSDocument.SaveOperationType,
        completionHandler: @escaping (Error?) -> Void
    ) {
        guard let model else {
            completionHandler(CocoaError(.fileWriteNoPermission))
            return
        }
        Task {
            guard await model.settleFormEdits() else {
                completionHandler(CocoaError(.userCancelled))
                return
            }
            super.save(to: url, ofType: typeName, for: saveOperation, completionHandler: completionHandler)
        }
    }

    override func canClose(withDelegate delegate: Any, shouldClose shouldCloseSelector: Selector?, contextInfo: UnsafeMutableRawPointer?) {
        model?.canvas?.finishFormEditing()
        if let pending = model?.editTask {
            Task {
                await pending.value
                finishCloseRequest(delegate, selector: shouldCloseSelector, context: contextInfo)
            }
        } else {
            finishCloseRequest(delegate, selector: shouldCloseSelector, context: contextInfo)
        }
    }

    private func finishCloseRequest(_ delegate: Any, selector: Selector?, context: UnsafeMutableRawPointer?) {
        super.canClose(withDelegate: delegate, shouldClose: selector, contextInfo: context)
    }

    override func close() {
        model?.close()
        super.close()
    }
}

@MainActor
private final class SessionUndoManager: UndoManager {
    private weak var model: ViewerModel?

    init(model: ViewerModel) {
        self.model = model
        super.init()
    }

    override var canUndo: Bool { model?.canEdit == true && model?.state?.undoLabel != nil }
    override var canRedo: Bool { model?.canEdit == true && model?.state?.redoLabel != nil }
    override var undoActionName: String { model?.state?.undoLabel ?? "" }
    override var redoActionName: String { model?.state?.redoLabel ?? "" }
    override func undo() {
        if canUndo { model?.historyChange(redo: false) }
    }
    override func redo() {
        if canRedo { model?.historyChange(redo: true) }
    }
}
