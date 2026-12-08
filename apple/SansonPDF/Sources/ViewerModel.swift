import AppKit
import Observation
import SansonCore

@MainActor
@Observable
final class ViewerModel {
    enum Command {
        case zoomBy(Float), zoomTo(Float), fitWidth, fitPage, page(Int)
    }

    private static var engineTask: Task<PdfEngine, Error>?

    let source: URL?
    private(set) var info: DocumentInfo?
    private(set) var loading = false
    private(set) var passwordRequired = false
    private(set) var error: String?
    var currentPage = 0
    var zoom: Float = 1
    var showPagePicker = false
    @ObservationIgnored weak var canvas: PageScrollView?
    @ObservationIgnored var command: Command? {
        didSet {
            if let command { canvas?.perform(command) }
        }
    }

    private var engine: PdfEngine?
    private var openTask: Task<Void, Never>?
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
                let document = try await engine.open(path: source.path, password: password)
                guard !Task.isCancelled else {
                    try? await engine.close(doc: document.id)
                    return
                }
                self.engine = engine
                info = document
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
        if let engine, let info {
            Task { try? await engine.close(doc: info.id) }
        }
        info = nil
        engine = nil
    }

    func thumbnail(for page: Int) -> CGImage? {
        thumbnails.object(forKey: NSNumber(value: page))
    }

    func loadThumbnail(for page: Int) async -> CGImage? {
        if let cached = thumbnail(for: page) { return cached }
        guard let image = try? await render(page, options: .thumbnail(maxPx: 256)),
              !Task.isCancelled else { return nil }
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
