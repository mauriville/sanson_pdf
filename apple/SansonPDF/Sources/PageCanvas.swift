import AppKit
import SansonCore
import SwiftUI

struct PageCanvas: NSViewRepresentable {
    let model: ViewerModel
    let document: DocumentInfo
    let fields: [FormField]
    let highlightFields: Bool
    let signaturePlacement: SignaturePlacement?
    let formEnabled: Bool
    let layoutPreview: PdfTool?

    func makeNSView(context: Context) -> PageScrollView {
        PageScrollView(model: model, document: document)
    }

    func updateNSView(_ view: PageScrollView, context: Context) {
        view.updateForms(fields, highlight: highlightFields, enabled: formEnabled)
        view.updateSignature(signaturePlacement)
        view.updateLayoutPreview(layoutPreview)
    }

    static func dismantleNSView(_ view: PageScrollView, coordinator: ()) {
        view.cancelRenders()
    }
}

@MainActor
final class PageScrollView: NSScrollView {
    private struct RenderKey: Equatable {
        let page: Int
        let bucket: UInt32
        let fieldVersion: UInt64
        var cacheKey: NSString { "\(page):\(bucket):\(fieldVersion)" as NSString }
    }

    private final class PageTile: NSView {
        let image = NSImageView()
        let message = NSTextField(labelWithString: "Rendering page…")
        var key: RenderKey?
        var task: Task<Void, Never>?
        var form: FormOverlay?
        var preview: PreviewHost?

        override init(frame: NSRect) {
            super.init(frame: frame)
            wantsLayer = true
            layer?.backgroundColor = NSColor.white.cgColor
            layer?.shadowColor = NSColor.black.cgColor
            layer?.shadowOpacity = 0.14
            layer?.shadowRadius = 5
            layer?.shadowOffset = CGSize(width: 0, height: -2)
            image.imageScaling = .scaleAxesIndependently
            image.frame = bounds
            image.autoresizingMask = [.width, .height]
            addSubview(image)
            message.textColor = .darkGray
            message.translatesAutoresizingMaskIntoConstraints = false
            addSubview(message)
            NSLayoutConstraint.activate([
                message.centerXAnchor.constraint(equalTo: centerXAnchor),
                message.centerYAnchor.constraint(equalTo: centerYAnchor),
            ])
        }

        required init?(coder: NSCoder) { nil }
    }

    private final class PreviewHost: NSHostingView<LayoutPreview> {
        var interactive = false
        override func hitTest(_ point: NSPoint) -> NSView? {
            interactive ? super.hitTest(point) : nil
        }
    }

    private final class PaperDesk: NSView {
        override var isFlipped: Bool { true }
    }

    private static let gap: Float = 24
    private weak var model: ViewerModel?
    private let sizes: [PageSize]
    private let desk = PaperDesk()
    private let cache = NSCache<NSString, NSImage>()
    private var pageLayout: PageLayout
    private var frames: [PageFrame]
    private var tiles: [Int: PageTile] = [:]
    private var zoom: Float = 1
    private var updating = false
    private var fittedInitially = false
    private var currentPage = 0
    private let openingPage: Int
    private var pageFields: [UInt32: [FormField]] = [:]
    private var highlights = true
    private var layoutPreview: PdfTool?
    private var formEnabled = true
    private var signatureView: SignatureStampView?

    init(model: ViewerModel, document: DocumentInfo) {
        self.model = model
        sizes = document.pageSizes
        zoom = model.zoom
        currentPage = model.currentPage
        openingPage = model.currentPage
        pageFields = Dictionary(grouping: model.fields, by: \.id.pageIndex)
        highlights = model.highlightFields
        formEnabled = model.canFill
        let layout = PageLayout(pages: document.pageSizes, zoom: model.zoom, gap: Self.gap)
        pageLayout = layout
        frames = layout.frames()
        super.init(frame: .zero)
        cache.countLimit = 8
        cache.totalCostLimit = 80 * 1024 * 1024
        hasVerticalScroller = true
        hasHorizontalScroller = true
        autohidesScrollers = true
        backgroundColor = .underPageBackgroundColor
        documentView = desk
        model.canvas = self
    }

    required init?(coder: NSCoder) { nil }
    override var acceptsFirstResponder: Bool { true }

    override func layout() {
        super.layout()
        guard !updating else { return }
        if !fittedInitially, contentSize.width > 100, !frames.isEmpty {
            fittedInitially = true
            resizeDesk()
            if model?.pageRevision == 0, model?.restoresPosition == false, model?.defaultFitWidth == true { perform(.fitWidth) }
            else { jump(to: openingPage) }
        }
        refresh()
    }

    override func viewDidChangeBackingProperties() {
        super.viewDidChangeBackingProperties()
        refresh()
    }

    override func reflectScrolledClipView(_ clipView: NSClipView) {
        super.reflectScrolledClipView(clipView)
        refresh()
    }

    override func magnify(with event: NSEvent) {
        setZoom(zoom * (1 + Float(event.magnification)), anchor: event.locationInWindow)
    }

    override func scrollWheel(with event: NSEvent) {
        if event.modifierFlags.contains(.command), event.scrollingDeltaY != 0 {
            let factor = exp(Float(event.scrollingDeltaY) * 0.012)
            setZoom(zoom * factor, anchor: event.locationInWindow)
        } else {
            super.scrollWheel(with: event)
        }
    }

    func perform(_ command: ViewerModel.Command) {
        guard !frames.isEmpty else { return }
        switch command {
        case .zoomBy(let factor): setZoom(zoom * factor)
        case .zoomTo(let value): setZoom(value)
        case .fitWidth, .fitPage:
            let width = max(1, Float(contentSize.width) - 2 * Self.gap)
            let height: Float?
            if case .fitPage = command {
                height = max(1, Float(contentSize.height) - 2 * Self.gap)
            } else {
                height = nil
            }
            if let fit = fitZoom(page: sizes[currentPage], width: width, height: height) {
                setZoom(fit)
                jump(to: currentPage)
            }
        case .page(let page): jump(to: page)
        }
    }

    func cancelRenders() {
        for tile in tiles.values { tile.task?.cancel() }
    }

    func updateForms(_ fields: [FormField], highlight: Bool, enabled: Bool) {
        pageFields = Dictionary(grouping: fields, by: \.id.pageIndex)
        highlights = highlight
        formEnabled = enabled
        for (page, tile) in tiles { updateForm(on: tile, page: page) }
    }

    func invalidateFormPages(_ pages: Set<Int>) {
        guard let model else { return }
        updateForms(model.fields, highlight: model.highlightFields, enabled: model.canFill)
        for page in pages {
            guard let tile = tiles[page] else { continue }
            tile.key = nil
            enqueue(page)
        }
    }

    func finishFormEditing() {
        if tiles.values.contains(where: { $0.form?.containsFocus() == true }) {
            window?.makeFirstResponder(self)
        }
    }

    override func mouseDown(with event: NSEvent) {
        finishFormEditing()
        super.mouseDown(with: event)
    }

    func moveFieldFocus(backwards: Bool) -> Bool {
        guard let field = tiles.values.lazy.compactMap({ $0.form?.focusedField }).first else { return false }
        focusField(after: field, offset: backwards ? -1 : 1)
        return true
    }

    func focusField(after field: FieldId, offset: Int) {
        guard let model else { return }
        let ordered = model.fields.filter(\.canFill)
        guard let index = ordered.firstIndex(where: { $0.id == field }), !ordered.isEmpty else { return }
        finishFormEditing()
        let next = ordered[(index + offset + ordered.count) % ordered.count]
        _ = focusFormField(next)
    }

    @discardableResult
    func focusFormField(_ field: FormField) -> Bool {
        let page = Int(field.id.pageIndex)
        guard frames.indices.contains(page) else { return false }
        if !contentView.bounds.intersects(rect(for: page)) { jump(to: page) }
        refresh()
        let frame = rect(for: page)
        let x = frame.minX + CGFloat(field.bounds.left) * CGFloat(zoom)
        let y = frame.minY + CGFloat(field.bounds.top) * CGFloat(zoom)
        if !contentView.bounds.insetBy(dx: 12, dy: 30).contains(CGPoint(x: x, y: y)) {
            let left = contentView.bounds.minX
            let top = contentView.bounds.minY
            scroll(to: CGPoint(
                x: x < left || x > contentView.bounds.maxX ? x - 24 : left,
                y: y < top || y > contentView.bounds.maxY - 60 ? y - 32 : top
            ))
        }
        return tiles[page]?.form?.focus(field.id) == true
    }

    private func updateForm(on tile: PageTile, page: Int) {
        let fields = pageFields[UInt32(page), default: []]
        guard let model, model.info?.encrypted == false, fields.contains(where: \.canFill) else {
            tile.form?.removeFromSuperview()
            tile.form = nil
            return
        }
        let form = tile.form ?? FormOverlay(model: model)
        if form.superview == nil {
            tile.form = form
            tile.addSubview(form)
        }
        form.frame = tile.bounds
        form.update(fields: fields, zoom: CGFloat(zoom), highlight: highlights, enabled: formEnabled)
    }

    private func jump(to page: Int) {
        guard frames.indices.contains(page) else { return }
        scroll(to: CGPoint(x: contentView.bounds.minX, y: CGFloat(frames[page].top - Self.gap)))
    }

    private func setZoom(_ value: Float, anchor: CGPoint? = nil) {
        let next = clampZoom(zoom: value)
        guard next != zoom, !frames.isEmpty else { return }
        let bounds = contentView.bounds
        let point = anchor.map { contentView.convert($0, from: nil) }
            ?? CGPoint(x: bounds.midX, y: bounds.midY)
        let offset = CGPoint(x: point.x - bounds.minX, y: point.y - bounds.minY)
        let visible = pageLayout.visiblePages(top: Float(point.y), height: 1)
        let page = min(Int(visible.start), frames.count - 1)
        let oldFrame = rect(for: page)
        let fraction = CGPoint(x: (point.x - oldFrame.minX) / max(1, oldFrame.width),
                               y: (point.y - oldFrame.minY) / max(1, oldFrame.height))
        zoom = next
        pageLayout = PageLayout(pages: sizes, zoom: next, gap: Self.gap)
        frames = pageLayout.frames()
        updating = true
        resizeDesk()
        updating = false
        let frame = rect(for: page)
        scroll(to: CGPoint(x: frame.minX + frame.width * fraction.x - offset.x,
                           y: frame.minY + frame.height * fraction.y - offset.y))
        Task { [weak self] in
            guard let self, model?.canvas === self else { return }
            model?.zoom = zoom
        }
    }

    private func scroll(to point: CGPoint) {
        let proposed = CGRect(origin: point, size: contentView.bounds.size)
        contentView.scroll(to: contentView.constrainBoundsRect(proposed).origin)
        reflectScrolledClipView(contentView)
    }

    private func resizeDesk() {
        let lastPageTop = CGFloat((frames.last?.top ?? Self.gap) - Self.gap)
        let size = CGSize(width: max(CGFloat(pageLayout.width()), contentSize.width),
                          height: max(CGFloat(pageLayout.height()) + 44, lastPageTop + contentSize.height))
        if desk.frame.size != size { desk.setFrameSize(size) }
    }

    private func rect(for index: Int) -> CGRect {
        let page = frames[index]
        return CGRect(x: (desk.bounds.width - CGFloat(page.width)) / 2,
                      y: CGFloat(page.top), width: CGFloat(page.width), height: CGFloat(page.height))
    }

    func visiblePageCenter(_ page: Int) -> CGPoint? {
        guard frames.indices.contains(page) else { return nil }
        let frame = rect(for: page)
        let visible = frame.intersection(contentView.bounds)
        guard !visible.isNull, !visible.isEmpty else { return nil }
        return CGPoint(x: (visible.midX - frame.minX) / CGFloat(zoom),
                       y: (visible.midY - frame.minY) / CGFloat(zoom))
    }

    func updateSignature(_ placement: SignaturePlacement?) {
        guard let placement, let model, frames.indices.contains(placement.page) else {
            signatureView?.removeFromSuperview()
            signatureView = nil
            return
        }
        let page = rect(for: placement.page)
        let scale = CGFloat(zoom)
        let stamp = signatureView ?? SignatureStampView(model: model)
        signatureView = stamp
        stamp.image.image = placement.signature.image
        stamp.pageScale = scale
        stamp.pageSize = CGSize(width: page.width / scale, height: page.height / scale)
        stamp.frame = CGRect(x: page.minX + placement.rect.minX * scale,
                             y: page.minY + placement.rect.minY * scale,
                             width: placement.rect.width * scale, height: placement.rect.height * scale)
        if stamp.superview == nil { desk.addSubview(stamp, positioned: .above, relativeTo: nil) }
    }

    func updateLayoutPreview(_ tool: PdfTool?) {
        layoutPreview = tool
        for (page, tile) in tiles { updatePreview(tile, page: page) }
    }

    private func updatePreview(_ tile: PageTile, page: Int) {
        guard let layoutPreview, let model else {
            tile.preview?.removeFromSuperview()
            tile.preview = nil
            return
        }
        if case let .crop(_, _, _, _, target?) = layoutPreview, Int(target) != page {
            tile.preview?.removeFromSuperview()
            tile.preview = nil
            return
        }
        let view = LayoutPreview(tool: layoutPreview, page: page, pageCount: frames.count,
                                 scale: CGFloat(zoom), model: model)
        let host = tile.preview ?? PreviewHost(rootView: view)
        // Keep the same hosted view during a crop drag so its gesture state survives.
        if case .crop = layoutPreview {
            if !host.interactive || host.rootView.scale != view.scale { host.rootView = view }
            host.interactive = true
        } else {
            host.rootView = view
            host.interactive = false
        }
        host.frame = tile.bounds
        if host.superview == nil {
            tile.preview = host
            tile.addSubview(host)
        }
    }

    private func refresh() {
        guard !updating, !frames.isEmpty, contentSize.height > 1 else { return }
        updating = true
        defer { updating = false }
        resizeDesk()
        let bounds = contentView.bounds
        let visible = pageLayout.visiblePages(top: Float(bounds.minY), height: Float(bounds.height))
        let start = Int(visible.start)
        let end = min(frames.count, start + Int(visible.count))
        let wanted = max(0, start - 1)..<min(frames.count, end + 1)
        for page in tiles.keys.filter({ !wanted.contains($0) }) {
            let tile = tiles.removeValue(forKey: page)
            if tile?.form?.containsFocus() == true { window?.makeFirstResponder(self) }
            tile?.task?.cancel()
            tile?.removeFromSuperview()
        }
        let selected = min(start, frames.count - 1)
        if selected != currentPage {
            currentPage = selected
            Task { [weak self] in
                guard let self, model?.canvas === self else { return }
                model?.currentPage = currentPage
            }
        }
        for page in wanted {
            let tile = tiles[page] ?? PageTile(frame: rect(for: page))
            if tile.superview == nil {
                tiles[page] = tile
                tile.setAccessibilityElement(true)
                tile.setAccessibilityRole(.image)
                tile.setAccessibilityLabel("Page \(page + 1)")
                desk.addSubview(tile, positioned: .below, relativeTo: signatureView)
            }
            tile.frame = rect(for: page)
            updateForm(on: tile, page: page)
            updatePreview(tile, page: page)
        }
        // Queue the visible pages before opportunistic renders above and below.
        for page in start..<end { enqueue(page) }
        for page in wanted where !(start..<end).contains(page) { enqueue(page) }
        updateSignature(model?.signaturePlacement)
    }

    private func enqueue(_ page: Int) {
        guard let tile = tiles[page], let model else { return }
        let size = sizes[page]
        let scale = boundedRenderScale(widthPt: size.widthPt, heightPt: size.heightPt,
                                       zoom: zoom, scaleFactor: Float(window?.backingScaleFactor ?? 1))
        let key = RenderKey(page: page, bucket: renderBucket(scale: scale),
                            fieldVersion: model.fieldVersion(for: page))
        guard tile.key != key else { return }
        tile.key = key
        tile.task?.cancel()
        if let cached = cache.object(forKey: key.cacheKey) {
            tile.image.image = cached
            tile.message.isHidden = true
            return
        }
        if tile.image.image == nil, let preview = model.thumbnail(for: page) {
            tile.image.image = NSImage(cgImage: preview, size: .zero)
        }
        tile.message.stringValue = "Rendering page…"
        tile.message.isHidden = tile.image.image != nil
        tile.task = Task { [weak self, weak tile, weak model] in
            do {
                guard let cgImage = try await model?.render(page, options: .page(scale: Float(key.bucket) / 100)),
                      !Task.isCancelled, let tile, tile.key == key else { return }
                let image = NSImage(cgImage: cgImage, size: .zero)
                self?.cache.setObject(image, forKey: key.cacheKey, cost: cgImage.bytesPerRow * cgImage.height)
                tile.image.image = image
                tile.message.isHidden = true
            } catch {
                guard !Task.isCancelled, let tile, tile.key == key else { return }
                tile.message.stringValue = "Couldn’t render page \(page + 1)"
                tile.message.isHidden = tile.image.image != nil
            }
        }
    }
}
