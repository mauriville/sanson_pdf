import AppKit
import ImageIO
import SansonCore
import SwiftUI
import UniformTypeIdentifiers

struct SavedSignature: Identifiable {
    let id: URL
    let png: Data
    let image: NSImage
}

struct SignaturePlacement {
    let signature: SavedSignature
    let page: Int
    var rect: CGRect
}

private enum SignatureStore {
    static func folder() throws -> URL {
        if let path = UserDefaults.standard.string(forKey: Preferences.signatureFolder), !path.isEmpty {
            return URL(fileURLWithPath: path, isDirectory: true)
        }
        let root = try FileManager.default.url(for: .applicationSupportDirectory, in: .userDomainMask,
                                               appropriateFor: nil, create: true)
        let folder = root.appendingPathComponent("SansonPDF/Signatures", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        return folder
    }

    static func load() throws -> [SavedSignature] {
        try FileManager.default.contentsOfDirectory(at: folder(), includingPropertiesForKeys: nil)
            .sorted { $0.lastPathComponent < $1.lastPathComponent }
            .compactMap { url in
                guard url.pathExtension == "png", let data = try? Data(contentsOf: url),
                      let image = NSImage(data: data) else { return nil }
                return SavedSignature(id: url, png: data, image: image)
            }
    }

    static func save(_ data: Data) throws -> SavedSignature {
        guard let image = NSImage(data: data) else { throw CocoaError(.fileReadCorruptFile) }
        let url = try folder().appendingPathComponent(UUID().uuidString).appendingPathExtension("png")
        try data.write(to: url, options: .atomic)
        return SavedSignature(id: url, png: data, image: image)
    }
}

struct SignatureLibrary: View {
    let onChoose: (SavedSignature) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var library: [SavedSignature] = []
    @State private var strokes: [[CGPoint]] = []
    @State private var drawing = false
    @State private var importing = false
    @State private var error: String?
    private let pad = CGSize(width: 400, height: 136)

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text("Signatures").font(.title2.weight(.semibold))
            Text(drawing ? "Draw with your mouse or trackpad." : "Choose a saved signature, draw one, or import an image.")
                .foregroundStyle(.secondary)
            if drawing {
                Canvas { context, _ in
                    context.stroke(signaturePath(strokes), with: .color(.black),
                                   style: StrokeStyle(lineWidth: 2.4, lineCap: .round, lineJoin: .round))
                }
                .frame(width: pad.width, height: pad.height)
                .background(.white, in: RoundedRectangle(cornerRadius: 8))
                .overlay { RoundedRectangle(cornerRadius: 8).strokeBorder(.secondary.opacity(0.4)) }
                .gesture(DragGesture(minimumDistance: 0).onChanged { value in
                    if !drawingStroke { strokes.append([value.startLocation]); drawingStroke = true }
                    let point = CGPoint(x: min(pad.width - 2, max(2, value.location.x)),
                                        y: min(pad.height - 2, max(2, value.location.y)))
                    strokes[strokes.count - 1].append(point)
                }.onEnded { _ in drawingStroke = false })
                .accessibilityLabel("Signature drawing pad")
                HStack {
                    Button("Clear") { strokes.removeAll() }.disabled(strokes.isEmpty)
                    Spacer()
                    Button("Back") { drawing = false; strokes.removeAll() }
                    Button("Save and Place") { saveDrawing() }
                        .disabled(!strokes.contains { stroke in stroke.contains { $0 != stroke.first } })
                        .keyboardShortcut(.defaultAction)
                }
            } else {
                if library.isEmpty {
                    Text("No saved signatures").foregroundStyle(.secondary).padding(.vertical, 18)
                } else {
                    ScrollView {
                        LazyVGrid(columns: [GridItem(.adaptive(minimum: 114))], spacing: 10) {
                            ForEach(Array(library.enumerated()), id: \.element.id) { index, signature in
                                Button { select(signature) } label: {
                                    Image(nsImage: signature.image).resizable().scaledToFit()
                                        .padding(8).frame(height: 62).frame(maxWidth: .infinity)
                                        .background(.white, in: RoundedRectangle(cornerRadius: 6))
                                }
                                .buttonStyle(.plain)
                                .accessibilityLabel("Place saved signature \(index + 1)")
                                .contextMenu {
                                    Button("Delete Saved Signature", role: .destructive) { remove(signature) }
                                }
                            }
                        }
                    }
                    .frame(maxHeight: 210)
                }
                HStack {
                    Button("Draw") { drawing = true }
                    Button("Import Image…") { importing = true }
                    Spacer()
                    Button("Done") { dismiss() }.keyboardShortcut(.cancelAction)
                }
            }
        }
        .padding(22)
        .frame(width: 444)
        .onAppear {
            do { library = try SignatureStore.load() }
            catch { self.error = error.localizedDescription }
        }
        .fileImporter(isPresented: $importing, allowedContentTypes: [.png, .jpeg, .heic]) { result in
            do {
                let url = try result.get()
                let scoped = url.startAccessingSecurityScopedResource()
                defer { if scoped { url.stopAccessingSecurityScopedResource() } }
                guard let source = CGImageSourceCreateWithURL(url as CFURL, nil),
                      let cgImage = CGImageSourceCreateThumbnailAtIndex(source, 0, [
                        kCGImageSourceCreateThumbnailFromImageAlways: true,
                        kCGImageSourceCreateThumbnailWithTransform: true,
                        kCGImageSourceThumbnailMaxPixelSize: 1600
                      ] as CFDictionary),
                      let png = NSBitmapImageRep(cgImage: cgImage).representation(using: .png, properties: [:])
                else { throw CocoaError(.fileReadCorruptFile) }
                try storeAndSelect(png)
            } catch { self.error = ViewerModel.message(for: error) }
        }
        .alert("Couldn’t use signature", isPresented: Binding(
            get: { error != nil }, set: { if !$0 { error = nil } }
        )) {
            Button("OK", role: .cancel) { error = nil }
        } message: { Text(error ?? "") }
    }

    @State private var drawingStroke = false

    private func select(_ signature: SavedSignature) {
        dismiss()
        onChoose(signature)
    }

    private func storeAndSelect(_ png: Data) throws {
        try select(SignatureStore.save(cleanSignature(image: png)))
    }

    private func saveDrawing() {
        let path = signaturePath(strokes)
        let renderer = ImageRenderer(content: path.stroke(.black, style: StrokeStyle(
            lineWidth: 2.4, lineCap: .round, lineJoin: .round
        )).frame(width: pad.width, height: pad.height))
        renderer.scale = 2
        do {
            guard let image = renderer.cgImage,
                  let data = NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:])
            else { throw CocoaError(.fileWriteUnknown) }
            try storeAndSelect(data)
        } catch { self.error = ViewerModel.message(for: error) }
    }

    private func remove(_ signature: SavedSignature) {
        do {
            try FileManager.default.removeItem(at: signature.id)
            library.removeAll { $0.id == signature.id }
        } catch { self.error = error.localizedDescription }
    }
}

@MainActor
final class SignatureStampView: NSView {
    let image = NSImageView()
    var pageScale: CGFloat = 1
    var pageSize: CGSize = .zero
    private weak var model: ViewerModel?
    private let handle = NSView()
    private var dragOrigin: CGPoint = .zero
    private var originalRect: CGRect = .zero
    private var resizing = false

    init(model: ViewerModel) {
        self.model = model
        super.init(frame: .zero)
        wantsLayer = true
        layer?.borderWidth = 1
        layer?.borderColor = NSColor.controlAccentColor.cgColor
        layer?.cornerRadius = 4
        layer?.backgroundColor = NSColor.controlAccentColor.withAlphaComponent(0.12).cgColor
        image.imageScaling = .scaleAxesIndependently
        addSubview(image)
        handle.wantsLayer = true
        handle.layer?.backgroundColor = NSColor.controlAccentColor.cgColor
        handle.layer?.cornerRadius = 3
        addSubview(handle)
        setAccessibilityElement(true)
        setAccessibilityRole(.image)
        setAccessibilityLabel("Signature preview")
    }

    required init?(coder: NSCoder) { nil }
    override var isFlipped: Bool { true }

    override func layout() {
        super.layout()
        image.frame = bounds
        handle.frame = CGRect(x: max(0, bounds.maxX - 10), y: max(0, bounds.maxY - 10), width: 10, height: 10)
    }

    override func hitTest(_ point: NSPoint) -> NSView? {
        super.hitTest(point) == nil ? nil : self
    }

    override func mouseDown(with event: NSEvent) {
        guard let placement = model?.signaturePlacement else { return }
        dragOrigin = event.locationInWindow
        originalRect = placement.rect
        let point = convert(event.locationInWindow, from: nil)
        resizing = handle.frame.insetBy(dx: -6, dy: -6).contains(point)
    }

    override func mouseDragged(with event: NSEvent) {
        guard let model, var placement = model.signaturePlacement else { return }
        let dx = (event.locationInWindow.x - dragOrigin.x) / pageScale
        let dy = (dragOrigin.y - event.locationInWindow.y) / pageScale
        var rect = originalRect
        if resizing {
            let aspect = rect.width / rect.height
            let limit = min(pageSize.width - rect.minX, (pageSize.height - rect.minY) * aspect)
            let width = min(limit, max(min(16, limit), rect.width + (dx + dy / aspect) / (1 + 1 / (aspect * aspect))))
            rect.size = CGSize(width: width, height: width / aspect)
        } else {
            rect.origin.x = min(pageSize.width - rect.width, max(0, rect.minX + dx))
            rect.origin.y = min(pageSize.height - rect.height, max(0, rect.minY + dy))
        }
        placement.rect = rect
        model.signaturePlacement = placement
        model.canvas?.updateSignature(placement)
    }
}

private func signaturePath(_ strokes: [[CGPoint]]) -> Path {
    Path { path in
        for stroke in strokes {
            guard let first = stroke.first, let last = stroke.last else { continue }
            path.move(to: first)
            for (point, next) in zip(stroke, stroke.dropFirst()) {
                path.addQuadCurve(to: CGPoint(x: (point.x + next.x) / 2, y: (point.y + next.y) / 2),
                                  control: point)
            }
            path.addLine(to: last)
        }
    }
}
