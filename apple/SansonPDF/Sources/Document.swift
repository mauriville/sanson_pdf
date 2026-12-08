import AppKit
import SansonCore

@objc(SansonDocument)
final class SansonDocument: NSDocument {
    private var source: URL?
    private var model: ViewerModel?

    override func read(from url: URL, ofType typeName: String) throws {
        // The Rust open is asynchronous. The document window presents progress and
        // handles password retries while AppKit manages the file URL and window.
        source = url
    }

    override func makeWindowControllers() {
        let viewer = ViewerModel(source: source)
        model = viewer
        let window = ViewerWindow(model: viewer)
        addWindowController(NSWindowController(window: window))
        viewer.open()
    }

    override func close() {
        model?.close()
        super.close()
    }
}
