import AppKit
import Observation
import SansonCore
import UniformTypeIdentifiers

@MainActor
@Observable
final class ViewerModel {
    enum Command {
        case zoomBy(Float), zoomTo(Float), fitWidth, fitPage, page(Int)
    }

    private static var engineTask: Task<PdfEngine, Error>?

    private(set) var source: URL?
    private(set) var state: SessionInfo?
    var info: DocumentInfo? { state?.document }
    var revision: UInt64 { state?.revision ?? 0 }
    private(set) var loading = false
    private(set) var passwordRequired = false
    private(set) var error: String?
    var currentPage = 0
    var zoom: Float = 1
    var showPagePicker = false
    var selection: Set<Int> = []
    var actionError: String?
    private(set) var busy = false
    var canEdit: Bool { info?.encrypted == false && !busy }
    var canDelete: Bool { canEdit && selectedPages.count < Int(info?.pageCount ?? 0) }
    var selectedPages: [UInt32] {
        let pages = selection.isEmpty ? [currentPage] : selection.sorted()
        return pages.map(UInt32.init)
    }
    let dragID = UUID().uuidString
    @ObservationIgnored var didChange: ((Bool) -> Void)?
    @ObservationIgnored weak var canvas: PageScrollView?
    @ObservationIgnored var command: Command? {
        didSet {
            if let command { canvas?.perform(command) }
        }
    }

    private var engine: PdfEngine?
    private(set) var session: DocumentSession?
    private var openTask: Task<Void, Never>?
    private(set) var editTask: Task<Void, Never>?
    private let thumbnails = NSCache<NSNumber, CGImage>()

    init(source: URL?) {
        self.source = source
        thumbnails.countLimit = 72
    }

    private static func sharedEngine() async throws -> PdfEngine {
        if let engineTask { return try await engineTask.value }
        let path = Bundle.main.privateFrameworksURL?.appendingPathComponent("libpdfium.dylib").path
        let task = Task.detached { try PdfEngine(pdfiumLibrary: path) }
        engineTask = task
        return try await task.value
    }

    func open(password: String? = nil) {
        guard let source, openTask == nil, info == nil else { return }
        loading = true
        passwordRequired = false
        error = nil
        openTask = Task {
            defer {
                loading = false
                openTask = nil
            }
            do {
                let engine = try await Self.sharedEngine()
                try Task.checkCancellation()
                let session = try await engine.openSession(path: source.path, password: password)
                guard !Task.isCancelled else { return }
                self.engine = engine
                self.session = session
                state = session.info()
            } catch SansonError.PasswordRequired {
                guard !Task.isCancelled else { return }
                passwordRequired = true
                if password != nil { error = "That password didn’t unlock the PDF." }
            } catch SansonError.OperationFailed(let message) {
                guard !Task.isCancelled else { return }
                error = message
            } catch {
                guard !Task.isCancelled else { return }
                self.error = error.localizedDescription
            }
        }
    }

    func close() {
        openTask?.cancel()
        state = nil
        session = nil
        engine = nil
    }

    func apply(_ edit: PageEdit) {
        guard canEdit, let session else { return }
        run {
            try session.apply(edit: edit)
        }
    }

    private func extract(_ pages: [UInt32], to url: URL) {
        guard canEdit, let session else { return }
        run {
            try session.extract(pages: pages, path: url.path)
            return nil
        }
    }

    func presentExtract(in window: NSWindow?, pages: [UInt32]? = nil) {
        guard canEdit, let window else { return }
        let targetPages = pages ?? selectedPages
        let panel = NSSavePanel()
        panel.allowedContentTypes = [.pdf]
        panel.nameFieldStringValue = "Extracted Pages.pdf"
        panel.beginSheetModal(for: window) { [weak self] response in
            if response == .OK, let url = panel.url { self?.extract(targetPages, to: url) }
        }
    }

    func presentInsert(in window: NSWindow?) {
        guard canEdit, let window else { return }
        let insertionPage = UInt32(currentPage + 1)
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.pdf]
        panel.prompt = "Insert"
        panel.message = "Insert the PDF after the current page."
        panel.beginSheetModal(for: window) { [weak self] response in
            if response == .OK, let url = panel.url, let self {
                apply(.merge(other: url.path, insertAt: insertionPage))
            }
        }
    }

    func revert(to url: URL, didRevert: @escaping () -> Void) {
        guard canEdit, let engine else { return }
        busy = true
        editTask = Task {
            defer {
                busy = false
                editTask = nil
            }
            do {
                let replacement = try await engine.openSession(path: url.path, password: nil)
                guard session != nil else { return }
                session = replacement
                source = url
                install(replacement.info())
                didRevert()
            } catch {
                actionError = Self.message(for: error)
            }
        }
    }

    func reorder(dragged: Int, before target: Int) -> Bool {
        guard canEdit, let info, let order = pageOrderAfterDrop(
            pageCount: info.pageCount,
            dragged: selection.contains(dragged) ? selectedPages : [UInt32(dragged)],
            target: UInt32(target)
        ) else { return false }
        apply(.reorder(order: order))
        return true
    }

    private func run(_ edit: @escaping @Sendable () throws -> SessionInfo?) {
        busy = true
        let work = Task.detached(operation: edit)
        editTask = Task {
            defer {
                busy = false
                editTask = nil
            }
            do {
                if let changed = try await work.value, session != nil {
                    install(changed)
                }
            } catch {
                if session != nil { actionError = Self.message(for: error) }
            }
        }
    }

    func historyChange(redo: Bool) {
        guard canEdit, let session else { return }
        run {
            try redo ? session.redo() : session.undo()
        }
    }

    func markSaved(content: UInt64, at url: URL) {
        guard let session else { return }
        session.markSaved(content: content, path: url.path)
        source = url
        install(session.info())
    }

    private func install(_ info: SessionInfo) {
        if info.revision != revision {
            canvas?.cancelRenders()
            thumbnails.removeAllObjects()
            let last = max(0, Int(info.document.pageCount) - 1)
            currentPage = min(last, currentPage)
            selection = []
        }
        state = info
        didChange?(info.document.dirty)
    }

    static func message(for error: Error) -> String {
        if case SansonError.OperationFailed(let message) = error { return message }
        return error.localizedDescription
    }

    func thumbnail(for page: Int) -> CGImage? {
        thumbnails.object(forKey: NSNumber(value: page))
    }

    func loadThumbnail(for page: Int) async -> CGImage? {
        if let cached = thumbnail(for: page) { return cached }
        let requestedRevision = revision
        guard let image = try? await render(page, options: .thumbnail(maxPx: 256)),
              !Task.isCancelled, requestedRevision == revision else { return nil }
        thumbnails.setObject(image, forKey: NSNumber(value: page))
        return image
    }

    func render(_ page: Int, options: RenderOptions) async throws -> CGImage? {
        guard let engine, let info, !Task.isCancelled else { return nil }
        let request = engine.beginRender(doc: info.id, page: UInt32(page), options: options)
        let bitmap = try await withTaskCancellationHandler {
            try await request.render()
        } onCancel: {
            request.cancel()
        }
        guard !Task.isCancelled else { return nil }
        return bitmap.flatMap(makePageImage)
    }
}

func makePageImage(_ bitmap: PageBitmap) -> CGImage? {
    let width = Int(bitmap.width)
    let height = Int(bitmap.height)
    let stride = width * 4
    guard width > 0, height > 0, bitmap.pixels.count / height == stride,
          bitmap.pixels.count % height == 0,
          let provider = CGDataProvider(data: bitmap.pixels as CFData) else { return nil }
    return CGImage(
        width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 32,
        bytesPerRow: stride, space: CGColorSpaceCreateDeviceRGB(),
        bitmapInfo: [.byteOrder32Little, CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipFirst.rawValue)],
        provider: provider, decode: nil, shouldInterpolate: true, intent: .defaultIntent
    )
}
