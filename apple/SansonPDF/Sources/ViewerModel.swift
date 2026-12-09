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
    var pageRevision: UInt64 { state?.pageRevision ?? 0 }
    var fields: [FormField] { state?.fields ?? [] }
    var highlightFields = UserDefaults.standard.object(forKey: Preferences.highlight) as? Bool ?? true
    private(set) var restoresPosition = false
    let defaultFitWidth = UserDefaults.standard.object(forKey: Preferences.fitWidth) as? Bool ?? true
    private(set) var loading = false
    private(set) var passwordRequired = false
    private(set) var error: String?
    var currentPage = 0
    var zoom: Float = 1
    var showPagePicker = false
    var showSignatures = false
    var showTools = false
    var toolSheet: ToolsInspector.Tool?
    var importedImages: [URL] = []
    var splitAfter: Int?
    var layoutPreview: PdfTool?
    var appearanceTab: ToolsInspector.Tool = .watermark
    var canApplyAppearance = false
    var appearanceApplied = false
    var cropDraft: CropDraft = .init()
    private(set) var toolRunning = false
    private(set) var toolError: String?
    private(set) var toolResult: ToolResult?
    var showToolResult = false
    var signaturePlacement: SignaturePlacement?
    var selection: Set<Int> = []
    var actionError: String?
    private(set) var busy = false
    var saving = false
    var canEdit: Bool { info?.encrypted == false && !busy && !saving }
    var canDelete: Bool { canEdit && selectedPages.count < Int(info?.pageCount ?? 0) }
    var selectedPages: [UInt32] {
        let pages = selection.isEmpty ? [currentPage] : selection.sorted()
        return pages.map(UInt32.init)
    }
    let dragID = UUID().uuidString
    @ObservationIgnored var didChange: ((Bool) -> Void)?
    @ObservationIgnored var sessionChanged: ((DocumentSession?) -> Void)?
    @ObservationIgnored weak var canvas: PageScrollView?
    @ObservationIgnored var command: Command? {
        didSet {
            if let command { canvas?.perform(command) }
        }
    }

    private var engine: PdfEngine?
    private(set) var session: DocumentSession? {
        didSet { sessionChanged?(session) }
    }
    private var openTask: Task<Void, Never>?
    private(set) var editTask: Task<Void, Never>?
    private let thumbnails = NSCache<NSNumber, CGImage>()
    private var fieldVersions: [UInt32: UInt64] = [:]
    private var formQueue: [(FieldId, FieldValue)] = []
    private var formFailure = false
    var canFill: Bool { info?.encrypted == false && !saving && (!busy || filling) }
    private var filling = false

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
                if let saved = UserDefaults.standard.dictionary(forKey: Preferences.positions)?[source.standardizedFileURL.path] as? [String: Double],
                   let page = saved["page"], let scale = saved["zoom"], page >= 0, page < Double(session.info().document.pageCount) {
                    currentPage = Int(page)
                    zoom = clampZoom(zoom: Float(scale))
                    restoresPosition = true
                }
                install(session.info())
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
        rememberPosition()
        openTask?.cancel()
        state = nil
        session = nil
        engine = nil
    }

    func rememberPosition() {
        guard let source, info != nil else { return }
        let defaults = UserDefaults.standard
        var positions = defaults.dictionary(forKey: Preferences.positions) ?? [:]
        let key = source.standardizedFileURL.path
        if positions.count >= 100, positions[key] == nil,
           let oldest = positions.min(by: { entry, other in
               ((entry.value as? [String: Double])?["date"] ?? 0) < ((other.value as? [String: Double])?["date"] ?? 0)
           })?.key { positions.removeValue(forKey: oldest) }
        positions[key] = ["page": Double(currentPage), "zoom": Double(zoom), "date": Date().timeIntervalSince1970]
        defaults.set(positions, forKey: Preferences.positions)
    }

    func apply(_ edit: PageEdit) {
        canvas?.finishFormEditing()
        if filling {
            Task {
                if await settleFormEdits() { apply(edit) }
            }
            return
        }
        guard canEdit, let session else { return }
        run {
            try session.apply(edit: edit)
        }
    }

    func submitField(_ field: FieldId, value: FieldValue) {
        guard canFill else { return }
        formQueue.append((field, value))
        if !filling { drainFormQueue() }
    }

    private func drainFormQueue() {
        guard let session, !formQueue.isEmpty else { return }
        formFailure = false
        busy = true
        filling = true
        editTask = Task {
            defer {
                busy = false
                filling = false
                editTask = nil
            }
            while !formQueue.isEmpty, self.session != nil {
                let (field, value) = formQueue.removeFirst()
                do {
                    let result = try await Task.detached { try session.setField(field: field, value: value) }.value
                    if self.session != nil { install(result) }
                } catch {
                    formFailure = true
                    actionError = Self.message(for: error)
                    canvas?.invalidateFormPages([Int(field.pageIndex)])
                }
            }
        }
    }

    func settleFormEdits() async -> Bool {
        canvas?.finishFormEditing()
        await editTask?.value
        return !formFailure
    }

    func dismissActionError() {
        actionError = nil
        formFailure = false
    }

    func flattenForms() {
        Task {
            guard await settleFormEdits(), canEdit, let session, !fields.isEmpty else { return }
            run { try session.flattenForms() }
        }
    }

    func runTool(_ tool: PdfTool, source external: URL?, output: URL) {
        guard !toolRunning else { return }
        if let source, source.resolvingSymlinksInPath().standardizedFileURL ==
            output.resolvingSymlinksInPath().standardizedFileURL {
            toolError = "Choose an output file other than the open PDF."
            toolResult = nil
            return
        }
        toolRunning = true
        toolError = nil
        toolResult = nil
        showToolResult = false
        Task {
            defer { toolRunning = false }
            guard await settleFormEdits() else { return }
            do {
                let engine = try await Self.sharedEngine()
                let session = external == nil ? self.session : nil
                let input = (external ?? source)?.path
                let path = output.path
                toolResult = try await Task.detached {
                    try engine.runTool(tool: tool, session: session, source: input, output: path)
                }.value
                showToolResult = true
            } catch { toolError = Self.message(for: error) }
        }
    }

    func dismissToolError() { toolError = nil }

    func applyLayoutTool(_ tool: PdfTool) {
        Task {
            guard await settleFormEdits(), canEdit, let session else { return }
            appearanceApplied = false
            run(onSuccess: { [weak self] in
                self?.showTools = false
                self?.appearanceApplied = true
            }) { try session.applyLayoutTool(tool: tool) }
        }
    }

    func applyAppearancePreview() {
        guard showTools, canApplyAppearance, let layoutPreview else { return }
        applyLayoutTool(layoutPreview)
    }

    func beginSignature(_ signature: SavedSignature) {
        guard canEdit, let info, info.pageSizes.indices.contains(currentPage),
              signature.image.size.width > 0, signature.image.size.height > 0 else { return }
        let page = currentPage
        let size = info.pageSizes[page]
        let width = CGFloat(size.widthPt)
        let height = CGFloat(size.heightPt)
        guard width > 0, height > 0 else { return }
        let aspect = signature.image.size.width / signature.image.size.height
        let stampWidth = min(width * 0.55, height * 0.25 * aspect, 180)
        let stampHeight = stampWidth / aspect
        let center = canvas?.visiblePageCenter(page) ?? CGPoint(x: width / 2, y: height / 2)
        signaturePlacement = SignaturePlacement(signature: signature, page: page, rect: CGRect(
            x: min(width - stampWidth, max(0, center.x - stampWidth / 2)),
            y: min(height - stampHeight, max(0, center.y - stampHeight / 2)),
            width: stampWidth, height: stampHeight
        ))
    }

    func placeSignature() async {
        guard let placement = signaturePlacement else { return }
        guard await settleFormEdits(), canEdit, let session,
              signaturePlacement?.signature.id == placement.signature.id else { return }
        let rect = placement.rect
        let png = placement.signature.png
        let page = UInt32(placement.page)
        signaturePlacement = nil
        run {
            try session.placeSignature(page: page, png: png,
                bounds: FieldBounds(left: Float(rect.minX), top: Float(rect.minY),
                                    right: Float(rect.maxX), bottom: Float(rect.maxY)))
        }
    }

    func fieldVersion(for page: Int) -> UInt64 { fieldVersions[UInt32(page), default: 0] }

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

    private func run(onSuccess: (() -> Void)? = nil, _ edit: @escaping @Sendable () throws -> SessionInfo?) {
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
                if session != nil { onSuccess?() }
            } catch {
                if session != nil { actionError = Self.message(for: error) }
            }
        }
    }

    func historyChange(redo: Bool) {
        canvas?.finishFormEditing()
        if filling {
            Task {
                if await settleFormEdits() { historyChange(redo: redo) }
            }
            return
        }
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
        let replacesLayout = info.document.id != self.info?.id || info.pageRevision != pageRevision
        var dirtyPages = Set<Int>()
        if replacesLayout {
            signaturePlacement = nil
            canvas?.cancelRenders()
            thumbnails.removeAllObjects()
            fieldVersions.removeAll()
            let last = max(0, Int(info.document.pageCount) - 1)
            currentPage = min(last, currentPage)
            selection = []
        } else if info.revision != revision {
            let previous = Dictionary(grouping: fields, by: \.id.pageIndex)
            let next = Dictionary(grouping: info.fields, by: \.id.pageIndex)
            for page in Set(previous.keys).union(next.keys) where previous[page] != next[page] {
                dirtyPages.insert(Int(page))
                fieldVersions[page] = info.revision
                thumbnails.removeObject(forKey: NSNumber(value: page))
            }
        }
        state = info
        if !dirtyPages.isEmpty { canvas?.invalidateFormPages(dirtyPages) }
        didChange?(info.document.dirty)
    }

    nonisolated static func message(for error: Error) -> String {
        if case SansonError.OperationFailed(let message) = error { return message }
        return error.localizedDescription
    }

    func thumbnail(for page: Int) -> CGImage? {
        thumbnails.object(forKey: NSNumber(value: page))
    }

    func loadThumbnail(for page: Int) async -> CGImage? {
        if let cached = thumbnail(for: page) { return cached }
        let requestedVersion = fieldVersion(for: page)
        let requestedDocument = info?.id
        let requestedLayout = pageRevision
        guard let image = try? await render(page, options: .thumbnail(maxPx: 256)),
              !Task.isCancelled, requestedVersion == fieldVersion(for: page),
              requestedLayout == pageRevision, requestedDocument == info?.id else { return nil }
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
