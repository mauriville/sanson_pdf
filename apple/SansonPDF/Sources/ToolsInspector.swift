import AppKit
import SansonCore
import SwiftUI
import UniformTypeIdentifiers

struct ToolsInspector: View {
    enum Tool: String, CaseIterable, Identifiable {
        case protect = "Protect", unlock = "Unlock", split = "Split", numbers = "Page Numbers"
        case watermark = "Watermark", crop = "Crop", repair = "Repair"
        case images = "PDF to Images", create = "Images to PDF", text = "Export Text"
        var id: Self { self }
        var folder: Bool { self == .split || self == .images }
    }

    let model: ViewerModel
    @State private var tool: Tool = .text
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
    @State private var left: Float = 0
    @State private var top: Float = 0
    @State private var right: Float = 0
    @State private var bottom: Float = 0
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
            Picker("Tool", selection: $tool) {
                ForEach(Tool.allCases) { Text($0.rawValue).tag($0) }
            }
            Section(tool.rawValue) {
                options
                Button(tool.folder ? "Choose Output Folder…" : "Export…", action: chooseOutput)
                    .disabled(!canRun || model.toolRunning || choosingOutput)
            }
            if model.toolRunning {
                ProgressView("Exporting…").controlSize(.small)
            }
            if let error = model.toolError {
                Label(error, systemImage: "exclamationmark.circle").foregroundStyle(.red)
                    .textSelection(.enabled)
            }
            if let result = model.toolResult, let path = result.paths.first {
                let url = URL(fileURLWithPath: path)
                Section {
                    Label(result.summary, systemImage: "checkmark.circle").foregroundStyle(.green)
                    Text(url.lastPathComponent).textSelection(.enabled)
                    Button("Open") {
                        if url.pathExtension.lowercased() == "pdf" { openPDF(at: url) }
                        else { NSWorkspace.shared.open(url) }
                    }
                    Button("Show in Finder") { NSWorkspace.shared.activateFileViewerSelecting([url]) }
                }
            }
        }
        .formStyle(.grouped)
        .inspectorColumnWidth(min: 275, ideal: 315, max: 420)
        .onAppear { if model.info?.encrypted == true { tool = .unlock } }
        .onChange(of: tool) { password = ""; owner = "" }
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
            TextField("Left (pt)", value: $left, format: .number)
            TextField("Top (pt)", value: $top, format: .number)
            TextField("Right (pt)", value: $right, format: .number)
            TextField("Bottom (pt)", value: $bottom, format: .number)
        case .repair:
            Button("Choose PDF…") { chooseFiles(types: [.pdf], multiple: false) { repairInput = $0.first } }
            if let repairInput { Text(repairInput.lastPathComponent).foregroundStyle(.secondary) }
            else { Text("Rewrite the current PDF, or choose a damaged file.").foregroundStyle(.secondary) }
        case .images:
            TextField("Resolution (DPI)", value: $dpi, format: .number)
            Picker("Format", selection: $jpeg) { Text("PNG").tag(false); Text("JPEG").tag(true) }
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
            Picker("Format", selection: $markdown) { Text("Plain text").tag(false); Text("Markdown").tag(true) }
        }
        if !canRun { Text("Choose a compatible input to continue.").font(.caption).foregroundStyle(.secondary) }
    }

    private var canRun: Bool {
        switch tool {
        case .create: return !images.isEmpty
        case .unlock: return model.info?.encrypted == true
        case .repair where repairInput != nil: return true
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
        case .crop: return .crop(left: left, top: top, right: right, bottom: bottom)
        case .repair: return .repair
        case .images: return .exportImages(dpi: dpi, jpeg: jpeg)
        case .create: return .createPdf(images: images.map(\.path), dpi: inputDpi, fit: fit)
        case .text: return .exportText(markdown: markdown)
        }
    }

    private func chooseOutput() {
        let selected = operation
        let source = tool == .repair ? repairInput : nil
        if tool.folder {
            let panel = NSOpenPanel()
            panel.canChooseFiles = false
            panel.canChooseDirectories = true
            panel.canCreateDirectories = true
            panel.prompt = "Export Here"
            present(panel) { if let url = panel.url { model.runTool(selected, source: source, output: url) } }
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
                    model.runTool(selected, source: source, output: url)
                }
            }
        }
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
        if let window = model.canvas?.window ?? NSApp.keyWindow { panel.beginSheetModal(for: window, completionHandler: finish) }
        else { panel.begin(completionHandler: finish) }
    }
}
