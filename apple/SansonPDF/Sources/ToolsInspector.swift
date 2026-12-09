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
    @State private var sheetTool: Tool
    private var tool: Tool { mode == nil ? model.appearanceTab : sheetTool }
    @State private var exportFormat = ExportFormat.pdf
    @Environment(\.dismiss) private var dismiss
    init(model: ViewerModel, mode: Tool? = nil) {
        self.model = model
        self.mode = mode
        _sheetTool = State(initialValue: mode == .export ? .pdf : mode == .standalone ? .create : mode ?? .watermark)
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
    @State private var linkMargins = false
    @State private var formatPreset = "{page} / {total}"
    @State private var dpi: Float = 144
    @State private var inputDpi: Float = 72
    @State private var jpeg = false
    @State private var markdown = false
    @State private var fit: ImagePageFit = .imageSize
    @State private var images: [URL] = []
    @State private var repairInput: URL?
    @State private var choosingOutput = false

    var body: some View {
        Group {
            if mode == nil { appearanceInspector } else { toolForm }
        }
        .inspectorColumnWidth(min: 310, ideal: 345, max: 440)
        .frame(minWidth: mode == nil ? nil : 350, minHeight: mode == nil ? nil : 280)
        .onAppear {
            if tool == .create { images = model.importedImages }
            if tool == .split, let page = model.splitAfter, let count = model.info?.pageCount, page + 1 < Int(count) {
                splitByRange = true
                ranges = "1-\(page + 1); \(page + 2)-\(count)"
            }
        }
        .onChange(of: operation, initial: true) { if mode == nil { model.layoutPreview = operation } }
        .onChange(of: canApply, initial: true) { if mode == nil { model.canApplyAppearance = canApply } }
        .onDisappear {
            if mode == nil {
                model.layoutPreview = nil
                model.canApplyAppearance = false
            }
        }
        .onChange(of: tool) { password = ""; owner = "" }
        .onChange(of: exportFormat) {
            sheetTool = exportFormat.tool
            jpeg = exportFormat == .jpeg
            markdown = exportFormat == .markdown
        }
    }

    private var canApply: Bool { canRun && model.canEdit && !model.toolRunning && !choosingOutput }

    private var appearanceInspector: some View {
        @Bindable var model = model
        return VStack(spacing: 0) {
            VStack(alignment: .leading, spacing: 9) {
                Text("Page Appearance").font(.headline)
                Picker("Page Appearance", selection: $model.appearanceTab) {
                    Text("Watermark").tag(Tool.watermark)
                    Text("Numbers").tag(Tool.numbers)
                    Text("Crop").tag(Tool.crop)
                }
                .labelsHidden()
                .pickerStyle(.segmented)
            }
            .padding(14)
            Divider()
            Form { Section(tool.rawValue) { options } }
                .formStyle(.grouped)
                .frame(maxHeight: .infinity)
            Divider()
            HStack {
                Button("Export Copy…", action: chooseOutput).disabled(!canApply)
                Spacer()
                Button("Reset", action: resetAppearance)
                Button("Apply", action: model.applyAppearancePreview)
                    .buttonStyle(.borderedProminent)
                    .keyboardShortcut(.defaultAction)
                    .disabled(!canApply)
            }
            .padding(12)
            .background(.bar)
        }
    }

    private var toolForm: some View {
        Form {
            if mode == .export {
                Picker("Format", selection: $exportFormat) {
                    ForEach(ExportFormat.allCases, id: \.self) { Text($0.rawValue).tag($0) }
                }
            } else if mode == .standalone {
                Picker("Tool", selection: $sheetTool) {
                    ForEach([Tool.create, .repair]) {
                        Text($0.rawValue).tag($0)
                    }
                }
            }
            Section(tool.rawValue) {
                options
                Button(tool.folder ? "Choose Output Folder…" : "Export…", action: chooseOutput)
                    .disabled(!canRun || model.toolRunning || choosingOutput)
                if mode != nil { Button("Done") { dismiss() }.keyboardShortcut(.cancelAction) }
            }
            if model.toolRunning {
                ProgressView("Exporting…").controlSize(.small)
            }
        }
        .formStyle(.grouped)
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
            Picker("Format", selection: $formatPreset) {
                Text("1").tag("{page}")
                Text("1 / 12").tag("{page} / {total}")
                Text("Page 1 of 12").tag("Page {page} of {total}")
                Text("Custom").tag("")
            }
            if formatPreset.isEmpty {
                TextField("Custom format", text: $format)
                Text("Use {page} and {total}.").font(.caption).foregroundStyle(.secondary)
            }
            Stepper("Start at \(start)", value: $start, in: 0...100_000)
            Stepper("Size: \(Int(numberSize)) pt", value: $numberSize, in: 1...100)
            Stepper("Margin: \(Int(margin)) pt", value: $margin, in: 0...300)
            numberPositionPicker
        case .watermark:
            TextField("Watermark text", text: $watermark)
                .font(.title3)
            HStack(spacing: 4) {
                ForEach(["DRAFT", "CONFIDENTIAL", "COPY", "SAMPLE"], id: \.self) { preset in
                    Button(preset) { watermark = preset }
                        .buttonStyle(.bordered).controlSize(.mini)
                        .tint(watermark == preset ? .accentColor : nil)
                }
            }
            amountSlider("Size", value: $watermarkSize, in: 1...250, label: "\(Int(watermarkSize)) pt")
            amountSlider("Opacity", value: $opacity, in: 0...1, label: "\(Int((opacity * 100).rounded()))%")
            amountSlider("Angle", value: $angle, in: -180...180, label: "\(Int(angle))°")
            HStack {
                Button("Diagonal") { angle = -45 }
                Button("Horizontal") { angle = 0 }
            }
        case .crop:
            @Bindable var model = model
            Picker("Pages", selection: $cropAll) {
                Text("This page").tag(false)
                Text("All pages").tag(true)
            }.pickerStyle(.segmented)
            Text("Drag the page handles or adjust the margins below.").font(.caption)
            Toggle("Link margins", isOn: $linkMargins)
            Grid(horizontalSpacing: 8, verticalSpacing: 8) {
                GridRow {
                    marginStepper("Top", $model.cropDraft.top).gridCellColumns(3)
                }
                GridRow {
                    marginStepper("Left", $model.cropDraft.left)
                    Image(systemName: "doc").font(.system(size: 30)).foregroundStyle(.secondary)
                        .accessibilityHidden(true)
                    marginStepper("Right", $model.cropDraft.right)
                }
                GridRow {
                    marginStepper("Bottom", $model.cropDraft.bottom).gridCellColumns(3)
                }
            }
            .frame(maxWidth: .infinity)
            .onChange(of: linkMargins) {
                if linkMargins {
                    let value = model.cropDraft.top
                    model.cropDraft = CropDraft(left: value, top: value, right: value, bottom: value)
                }
            }
            .onChange(of: model.cropDraft) { old, new in
                guard linkMargins else { return }
                let value = zip([old.left, old.top, old.right, old.bottom],
                                [new.left, new.top, new.right, new.bottom]).first { $0 != $1 }?.1
                if let value {
                    let linked = CropDraft(left: value, top: value, right: value, bottom: value)
                    if linked != new { model.cropDraft = linked }
                }
            }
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
        if !canRun, mode != nil { Text("Choose a compatible input to continue.").font(.caption).foregroundStyle(.secondary) }
    }

    private func amountSlider(_ title: String, value: Binding<Float>, in range: ClosedRange<Float>, label: String) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack { Text(title); Spacer(); Text(label).monospacedDigit().foregroundStyle(.secondary) }
            Slider(value: value, in: range).accessibilityLabel(title).accessibilityValue(label)
        }
    }

    private func marginStepper(_ title: String, _ value: Binding<Float>) -> some View {
        VStack(spacing: 3) {
            Text(title).font(.caption)
            Stepper(value: value, in: 0...2_000) {
                Text("\(Int(value.wrappedValue)) pt").monospacedDigit()
            }.accessibilityLabel("\(title) margin").controlSize(.small)
        }
    }

    private var numberPositionPicker: some View {
        VStack(spacing: 20) {
            positionRow([(.topLeft, "Top left"), (.topCenter, "Top center"), (.topRight, "Top right")])
            positionRow([(.bottomLeft, "Bottom left"), (.bottomCenter, "Bottom center"), (.bottomRight, "Bottom right")])
        }
        .padding(8)
        .background(.quaternary.opacity(0.28), in: RoundedRectangle(cornerRadius: 6))
        .overlay { RoundedRectangle(cornerRadius: 6).strokeBorder(.separator) }
        .frame(maxWidth: .infinity)
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Page number position")
    }

    private func positionRow(_ choices: [(NumberPosition, String)]) -> some View {
        HStack(spacing: 8) {
            ForEach(choices.indices, id: \.self) { index in
                let (choice, title) = choices[index]
                Button { position = choice } label: {
                    Text("1").monospacedDigit()
                        .frame(width: 25, height: 21)
                        .background(position == choice ? Color.accentColor : .clear, in: RoundedRectangle(cornerRadius: 4))
                        .foregroundStyle(position == choice ? Color.white : .secondary)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .help(title)
                .accessibilityLabel(title)
                .accessibilityAddTraits(position == choice ? .isSelected : [])
            }
        }
    }

    private func resetAppearance() {
        switch tool {
        case .watermark: watermark = "DRAFT"; watermarkSize = 64; opacity = 0.22; angle = -45
        case .numbers: format = "{page} / {total}"; formatPreset = format; start = 1; numberSize = 10; margin = 24; position = .bottomRight
        case .crop: model.cropDraft = .init(); cropAll = true; linkMargins = false
        default: break
        }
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
        case .numbers: return model.canFill && UInt32(exactly: start) != nil && !(formatPreset.isEmpty ? format : formatPreset).isEmpty
        case .watermark: return model.canFill && !watermark.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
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
        case .numbers: return .pageNumbers(format: formatPreset.isEmpty ? format : formatPreset,
                                           start: UInt32(clamping: start), fontSize: numberSize, margin: margin, position: position)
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
