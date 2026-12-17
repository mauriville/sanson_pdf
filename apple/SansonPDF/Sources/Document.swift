import AppKit
import SansonCore
import os

@objc(SansonDocument)
final class SansonDocument: NSDocument {
    private var source: URL?
    private var model: ViewerModel?
    private struct WriteState {
        var session: DocumentSession?
        var content: UInt64?
    }
    private let writeState = OSAllocatedUnfairLock(initialState: WriteState())

    override func read(from url: URL, ofType typeName: String) throws {
        // The Rust open is asynchronous. The document window presents progress and
        // handles password retries while AppKit manages the file URL and window.
        source = url
    }

    override func makeWindowControllers() {
        let viewer = ViewerModel(source: source)
        model = viewer
        viewer.sessionChanged = { [weak self] session in
            self?.writeState.withLock { $0.session = session }
        }
        let window = ViewerWindow(model: viewer, remembersSize: true)
        viewer.didChange = { [weak self, weak window] dirty in
            if let count = window?.model.info?.pageCount {
                window?.subtitle = count == 1 ? "1 page" : "\(count) pages"
            }
            guard let self, dirty != isDocumentEdited else { return }
            updateChangeCount(dirty ? .changeDone : .changeCleared)
        }
        undoManager = SessionUndoManager(model: viewer)
        addWindowController(NSWindowController(window: window))
        viewer.open()
    }

    override nonisolated func write(to url: URL, ofType typeName: String) throws {
        guard let session = writeState.withLock({ $0.session }) else {
            throw CocoaError(.fileWriteNoPermission)
        }
        unblockUserInteraction()
        do {
            let content = try session.writeCopy(path: url.path)
            writeState.withLock { $0.content = content }
        } catch {
            throw NSError(domain: "SansonPDF.Save", code: 1, userInfo: [
                NSLocalizedDescriptionKey: ViewerModel.message(for: error)
            ])
        }
    }

    override func canAsynchronouslyWrite(
        to url: URL, ofType typeName: String, for saveOperation: NSDocument.SaveOperationType
    ) -> Bool { true }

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
            guard !model.saving else {
                completionHandler(CocoaError(.userCancelled))
                return
            }
            model.saving = true
            writeState.withLock { $0.content = nil }
            super.save(to: url, ofType: typeName, for: saveOperation) { [self] error in
                let content = writeState.withLock { $0.content }
                if error == nil, let content, saveOperation == .saveOperation || saveOperation == .saveAsOperation {
                    model.markSaved(content: content, at: url)
                }
                model.saving = false
                completionHandler(error)
            }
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
