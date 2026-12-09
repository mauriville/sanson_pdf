import AppKit
import SansonCore
import SwiftUI
import UniformTypeIdentifiers

struct ToolsInspector: View {
    private enum ExportFormat: String, CaseIterable {
        case pdf = "PDF", png = "PNG", jpeg = "JPEG", text = "Plain Text", markdown = "Markdown"
        var tool: Tool {
            switch self {
            case .pdf: .pdf
            case .png, .jpeg: .images
            case .text, .markdown: .text
            }
        }
    }
    enum Tool: String, CaseIterable, Identifiable {
        case protect = "Protect", unlock = "Unlock", split = "Split", numbers = "Page Numbers"
        case watermark = "Watermark", crop = "Crop", repair = "Repair"
        case images = "Images", create = "New from Images", text = "Text", pdf = "PDF"
        case export = "Export As", standalone = "Standalone Tools"
        var id: Self { self }
        var folder: Bool { self == .split || self == .images }
    }

    let model: ViewerModel
    let mode: Tool?
    @State private var tool: Tool
    @State private var exportFormat = ExportFormat.pdf
    @Environment(\.dismiss) private var dismiss
    init(model: ViewerModel, mode: Tool? = nil) {
        self.model = model
        self.mode = mode
        _tool = State(initialValue: mode == .export ? .pdf : mode == .standalone ? .create : mode ?? .watermark)
    }
    @State private var password = ""
    @State private var owner = ""
    @State private var print = true
    @State private var copy = true
    @State private var modify = true
    @State private var annotate = true
    @State private var fill = true
    @State private var assemble = true
    @State private var count = 1
    @State private var splitByRange = false
    @State private var ranges = ""
    @State private var format = "{page} / {total}"
    @State private var start = 1
    @State private var numberSize: Float = 10
    @State private var margin: Float = 24
    @State private var position: NumberPosition = .bottomRight
    @State private var watermark = "DRAFT"
    @State private var watermarkSize: Float = 64
    @State private var opacity: Float = 0.22
    @State private var angle: Float = -45
    @State private var cropAll = true
    @State private var dpi: Float = 144
    @State private var inputDpi: Float = 72
    @State private var jpeg = false
    @State private var markdown = false
    @State private var fit: ImagePageFit = .imageSize
    @State private var images: [URL] = []
    @State private var repairInput: URL?
    @State private var choosingOutput = false

    var body: some View {
        Form {
            if mode == .export {
                Picker("Format", selection: $exportFormat) {
                    ForEach(ExportFormat.allCases, id: \.self) { Text($0.rawValue).tag($0) }
                }
            } else if mode == nil || mode == .standalone {
                Picker("Tool", selection: $tool) {
                    ForEach(mode == .standalone ? [Tool.create, .repair] : [Tool.watermark, .numbers, .crop]) {
                        Text($0.rawValue).tag($0)
                    }
                }
            }
            Section(tool.rawValue) {
                options
                if mode == nil {
                    Text("Preview is approximate. Apply updates the PDF.")
                        .font(.caption).foregroundStyle(.secondary)
                    Button("Apply to Document") { model.applyLayoutTool(operation) }
                        .buttonStyle(.borderedProminent)
                        .disabled(!canRun || model.toolRunning)
                }
                Button(tool.folder ? "Choose Output Folder…" : mode == nil ? "Export Copy…" : "Export…", action: chooseOutput)
                    .disabled(!canRun || model.toolRunning || choosingOutput)
                if mode != nil { Button("Done") { dismiss() }.keyboardShortcut(.cancelAction) }
            }
            if model.toolRunning {
                ProgressView("Exporting…").controlSize(.small)
            }
        }
        .formStyle(.grouped)
        .inspectorColumnWidth(min: 275, ideal: 315, max: 420)
        .frame(minWidth: mode == nil ? nil : 350, minHeight: mode == nil ? nil : 280)
        .onAppear {
            if tool == .create { images = model.importedImages }
            if tool == .split, let page = model.splitAfter, let count = model.info?.pageCount, page + 1 < Int(count) {
                splitByRange = true
                ranges = "1-\(page + 1); \(page + 2)-\(count)"
            }
        }
        .onChange(of: model.pageRevision) { if mode == nil { model.showTools = false } }
        .onChange(of: operation, initial: true) { if mode == nil { model.layoutPreview = operation } }
        .onDisappear { if mode == nil { model.layoutPreview = nil } }
        .onChange(of: tool) { password = ""; owner = "" }
        .onChange(of: exportFormat) {
            tool = exportFormat.tool
            jpeg = exportFormat == .jpeg
            markdown = exportFormat == .markdown
        }
    }

    @ViewBuilder private var options: some View {
        switch tool {
        case .protect:
            SecureField("Open password", text: $password)
            SecureField("Owner password (optional)", text: $owner)
            Toggle("Printing", isOn: $print)
            Toggle("Copying", isOn: $copy)
            Toggle("Editing", isOn: $modify)
            Toggle("Annotations", isOn: $annotate)
            Toggle("Form filling", isOn: $fill)
            Toggle("Page assembly", isOn: $assemble)
        case .unlock:
            SecureField("PDF password", text: $password)
        case .split:
            Picker("Split by", selection: $splitByRange) {
                Text("Pages per file").tag(false)
                Text("Page ranges").tag(true)
            }
            if splitByRange {
                TextField("Page ranges", text: $ranges, prompt: Text("1–3; 4–6"))
                Text("Separate output files with semicolons. Use a hyphen for each range.")
                    .font(.caption).foregroundStyle(.secondary)
            } else {
                TextField("Pages per file", value: $count, format: .number)
            }
        case .numbers:
            TextField("Format", text: $format)
            TextField("Start at", value: $start, format: .number)
            Text("Use {page} for the page number and {total} for the page count.")
                .font(.caption).foregroundStyle(.secondary)
            TextField("Font size (pt)", value: $numberSize, format: .number)
            TextField("Margin (pt)", value: $margin, format: .number)
            Picker("Position", selection: $position) {
                Text("Bottom right").tag(NumberPosition.bottomRight)
                Text("Bottom center").tag(NumberPosition.bottomCenter)
                Text("Top right").tag(NumberPosition.topRight)
                Text("Top center").tag(NumberPosition.topCenter)
            }
        case .watermark:
            TextField("Text", text: $watermark)
            TextField("Font size (pt)", value: $watermarkSize, format: .number)
            TextField("Angle (°)", value: $angle, format: .number)
            Slider(value: $opacity, in: 0...1) { Text("Opacity") }
        case .crop:
            @Bindable var model = model
            Text("Drag the page handles or enter margins.").font(.caption)
            Toggle("Same for all pages", isOn: $cropAll)
            TextField("Left (pt)", value: $model.cropDraft.left, format: .number)
            TextField("Top (pt)", value: $model.cropDraft.top, format: .number)
            TextField("Right (pt)", value: $model.cropDraft.right, format: .number)
            TextField("Bottom (pt)", value: $model.cropDraft.bottom, format: .number)
        case .repair:
            Button("Choose PDF…") { chooseFiles(types: [.pdf], multiple: false) { repairInput = $0.first } }
            if let repairInput { Text(repairInput.lastPathComponent).foregroundStyle(.secondary) }
            else { Text(model.error == nil ? "Rewrite the current PDF, or choose a damaged file." : "Try repairing the PDF that couldn’t be opened.").foregroundStyle(.secondary) }
        case .images:
            TextField("Resolution (DPI)", value: $dpi, format: .number)
        case .create:
            Button("Choose Images…") {
                chooseFiles(types: [.png, .jpeg, .tiff, .gif, .webP, .bmp], multiple: true) { images = $0 }
            }
            Text("\(images.count) images selected").foregroundStyle(.secondary)
            Picker("Page size", selection: $fit) {
                Text("Image size").tag(ImagePageFit.imageSize)
                Text("A4").tag(ImagePageFit.a4)
                Text("US Letter").tag(ImagePageFit.letter)
            }
            TextField("Image DPI", value: $inputDpi, format: .number)
        case .text:
            Text("Export the PDF’s selectable text. Scanned pages may contain no text.")
                .foregroundStyle(.secondary)
        case .pdf:
            Text("Export a PDF copy including unsaved changes.").foregroundStyle(.secondary)
        case .export, .standalone: EmptyView()
        }
        if !canRun { Text("Choose a compatible input to continue.").font(.caption).foregroundStyle(.secondary) }
    }

    private var canRun: Bool {
        switch tool {
        case .create: return !images.isEmpty
        case .unlock: return model.info?.encrypted == true
        case .repair where repairInput != nil || (model.error != nil && !model.passwordRequired && model.source != nil): return true
        case .protect: return model.canFill && !password.isEmpty
        case .split: return model.canFill && (splitByRange
            ? !ranges.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            : UInt32(exactly: count).map { $0 > 0 } == true)
        case .numbers: return model.canFill && UInt32(exactly: start) != nil
        default: return model.canFill
        }
    }

    private var operation: PdfTool {
        switch tool {
        case .protect: return .protect(password: password, ownerPassword: owner.isEmpty ? nil : owner,
            permissions: Permissions(print: print, copy: copy, modify: modify, annotate: annotate, fillForms: fill, assemble: assemble))
        case .unlock: return .unlock(password: password)
        case .split: return .split(pagesPerFile: UInt32(clamping: count),
                                  ranges: splitByRange ? ranges.replacingOccurrences(of: "–", with: "-") : nil)
        case .numbers: return .pageNumbers(format: format, start: UInt32(clamping: start), fontSize: numberSize, margin: margin, position: position)
        case .watermark: return .watermark(text: watermark, fontSize: watermarkSize, opacity: opacity, angle: angle)
        case .crop: return .crop(left: model.cropDraft.left, top: model.cropDraft.top,
                                 right: model.cropDraft.right, bottom: model.cropDraft.bottom,
                                 page: cropAll ? nil : UInt32(model.currentPage))
        case .repair: return .repair
        case .images: return .exportImages(dpi: dpi, jpeg: jpeg)
        case .create: return .createPdf(images: images.map(\.path), dpi: inputDpi, fit: fit)
        case .text: return .exportText(markdown: markdown)
        case .pdf, .export, .standalone: return .copyPdf
        }
    }

    private func chooseOutput() {
        let selected = operation
        let source = tool == .repair ? repairInput ?? (model.info == nil ? model.source : nil) : nil
        if tool.folder {
            let panel = NSOpenPanel()
            panel.canChooseFiles = false
            panel.canChooseDirectories = true
            panel.canCreateDirectories = true
            panel.prompt = "Export Here"
            present(panel) { if let url = panel.url { startExport(selected, source: source, output: url) } }
        } else {
            let panel = NSSavePanel()
            let ext = tool == .text ? (markdown ? "md" : "txt") : "pdf"
            panel.allowedContentTypes = [UTType(filenameExtension: ext) ?? .plainText]
            let stem = (source ?? model.source)?.deletingPathExtension().lastPathComponent ?? "Document"
            panel.nameFieldStringValue = "\(stem) - \(tool.rawValue).\(ext)"
            present(panel) {
                if let url = panel.url {
                    password = ""
                    owner = ""
                    startExport(selected, source: source, output: url)
                }
            }
        }
    }

    private func startExport(_ selected: PdfTool, source: URL?, output: URL) {
        model.runTool(selected, source: source, output: output)
        if mode != nil { dismiss() }
    }

    private func chooseFiles(types: [UTType], multiple: Bool, onChoose: @escaping ([URL]) -> Void) {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = types
        panel.allowsMultipleSelection = multiple
        present(panel) { onChoose(panel.urls) }
    }

    private func present(_ panel: NSSavePanel, onChoose: @escaping () -> Void) {
        choosingOutput = true
        let finish: (NSApplication.ModalResponse) -> Void = { response in
            choosingOutput = false
            if response == .OK { onChoose() }
        }
        if let window = NSApp.keyWindow ?? model.canvas?.window { panel.beginSheetModal(for: window, completionHandler: finish) }
        else { panel.begin(completionHandler: finish) }
    }
}
