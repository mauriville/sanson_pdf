import AppKit
import SansonCore
import SwiftUI
import UniformTypeIdentifiers

struct ViewerView: View {
    @Bindable var model: ViewerModel
    @Environment(\.accessibilityReduceTransparency) private var reduceTransparency
    @State private var password = ""
    @State private var pageNumber = ""
    @State private var columns: NavigationSplitViewVisibility = .all

    var body: some View {
        Group {
            if let document = model.info {
                NavigationSplitView(columnVisibility: $columns) {
                    sidebar(document)
                        .navigationSplitViewColumnWidth(min: 128, ideal: 164, max: 230)
                } detail: {
                    PageCanvas(model: model, document: document, fields: model.fields,
                               highlightFields: model.highlightFields, signaturePlacement: model.signaturePlacement,
                               formEnabled: model.canFill, layoutPreview: model.layoutPreview)
                        .id("\(document.id):\(model.pageRevision)")
                        .overlay(alignment: .bottom) {
                            if model.signaturePlacement != nil {
                                signatureControls
                                    .padding(.bottom, 18)
                            } else if model.showTools, model.layoutPreview != nil {
                                appearanceControls
                                    .padding(.bottom, 18)
                            } else {
                                controls(count: Int(document.pageCount))
                                    .padding(.bottom, 18)
                            }
                        }
                }
                .navigationSplitViewStyle(.balanced)
            } else {
                startView
            }
        }
        .inspector(isPresented: $model.showTools) { ToolsInspector(model: model) }
        .sheet(item: $model.toolSheet, onDismiss: { model.splitAfter = nil }) { tool in
            ToolsInspector(model: model, mode: tool)
        }
        .overlay(alignment: .topTrailing) {
            toolNotification.padding(16)
        }
        .task(id: model.showToolResult) {
            guard model.showToolResult else { return }
            try? await Task.sleep(for: .seconds(12))
            if !Task.isCancelled { model.showToolResult = false }
        }
        .task(id: model.appearanceApplied) {
            guard model.appearanceApplied else { return }
            try? await Task.sleep(for: .seconds(4))
            if !Task.isCancelled { model.appearanceApplied = false }
        }
        .toolbar {
            if let document = model.info {
                ToolbarItemGroup(placement: .automatic) {
                    Button { model.showSignatures = true } label: {
                        Label("Signatures", systemImage: "signature")
                    }
                    .help("Signatures")
                    .disabled(!model.canEdit)
                    Menu {
                        Button("Rotate Left", systemImage: "rotate.left") {
                            model.apply(.rotate(pages: model.selectedPages, degrees: -90))
                        }
                        Button("Rotate Right", systemImage: "rotate.right") {
                            model.apply(.rotate(pages: model.selectedPages, degrees: 90))
                        }
                        Divider()
                        Button("Insert PDF…", systemImage: "doc.badge.plus") {
                            model.presentInsert(in: model.canvas?.window)
                        }
                        Button("Delete Pages", systemImage: "trash", role: .destructive) {
                            model.apply(.delete(pages: model.selectedPages))
                        }.disabled(!model.canDelete)
                    } label: {
                        Label("Page Actions", systemImage: "rectangle.on.rectangle")
                    }
                    .help("Rotate, insert, or delete pages")
                    .disabled(!model.canEdit)
                    if document.encrypted {
                        Button { model.toolSheet = .unlock } label: {
                            Label("Remove Password", systemImage: "lock")
                        }.help("Export an unlocked copy")
                    }
                    if model.busy || model.saving { ProgressView().controlSize(.small).accessibilityLabel("Working on PDF") }
                }
            }
            #if compiler(>=6.4)
            if #available(macOS 26.1, *) {
                appearanceToolbarItem.visibilityPriority(.high)
            } else {
                appearanceToolbarItem
            }
            #else
            appearanceToolbarItem
            #endif
        }
        .sheet(isPresented: $model.showSignatures) {
            SignatureLibrary(onChoose: model.beginSignature)
        }
        .alert("Couldn’t complete PDF action", isPresented: Binding(
            get: { model.actionError != nil },
            set: { if !$0 { model.dismissActionError() } }
        )) {
            Button("OK", role: .cancel) { model.dismissActionError() }
        } message: {
            Text(model.actionError ?? "")
        }
        .dropDestination(for: URL.self) { urls, _ in
            let files = urls.filter { $0.isFileURL && $0.pathExtension.lowercased() == "pdf" }
            for file in files { openPDF(at: file) }
            let images = urls.filter(isSupportedToolImage)
            if !images.isEmpty { (NSApp.delegate as? AppDelegate)?.importImages(images) }
            return !files.isEmpty || !images.isEmpty
        }
        .sheet(isPresented: $model.showPagePicker) {
            VStack(alignment: .leading, spacing: 14) {
                Text("Go to Page").font(.headline)
                TextField("Page number", text: $pageNumber)
                    .textFieldStyle(.roundedBorder)
                    .accessibilityLabel("Page number")
                HStack {
                    Spacer()
                    Button("Cancel", role: .cancel) { model.showPagePicker = false }
                        .keyboardShortcut(.cancelAction)
                    Button("Go") {
                        if let page = validPage { model.command = .page(page - 1) }
                        model.showPagePicker = false
                    }
                    .keyboardShortcut(.defaultAction)
                    .disabled(validPage == nil)
                }
            }
            .padding(22)
            .frame(width: 280)
            .onAppear { pageNumber = String(model.currentPage + 1) }
        }
    }

    private var appearanceToolbarItem: some ToolbarContent {
        ToolbarItem(placement: .primaryAction) {
            Toggle(isOn: $model.showTools) { Label("Page Appearance", systemImage: "sidebar.trailing") }
                .toggleStyle(.button)
                .help("Page Appearance (⌥⌘I)")
                .disabled(model.info?.encrypted != false)
        }
    }

    @ViewBuilder private var toolNotification: some View {
        if model.toolRunning {
            ProgressView("Exporting…").controlSize(.small)
                .padding(12).background(.regularMaterial, in: RoundedRectangle(cornerRadius: 10))
        } else if model.showToolResult, let result = model.toolResult, let path = result.paths.first {
            let url = URL(fileURLWithPath: path)
            VStack(alignment: .leading, spacing: 6) {
                Label(result.summary, systemImage: "checkmark.circle")
                    .font(.headline)
                Text(url.lastPathComponent).foregroundStyle(.secondary).lineLimit(1)
                HStack {
                    Button("Open") {
                        if url.pathExtension.lowercased() == "pdf" { openPDF(at: url) }
                        else { NSWorkspace.shared.open(url) }
                    }
                    Button("Show in Finder") { NSWorkspace.shared.activateFileViewerSelecting([url]) }
                    Button { model.showToolResult = false } label: { Image(systemName: "xmark") }
                        .accessibilityLabel("Dismiss export result")
                }
            }
            .padding(12).background(.regularMaterial, in: RoundedRectangle(cornerRadius: 10))
        } else if let error = model.toolError {
            VStack(alignment: .leading, spacing: 6) {
                Label("Export failed", systemImage: "exclamationmark.circle").font(.headline)
                Text(error).textSelection(.enabled)
                Button("Dismiss") { model.dismissToolError() }
            }
            .padding(12).frame(maxWidth: 350, alignment: .leading)
            .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 10))
        } else if model.appearanceApplied {
            Label("Applied — ⌘Z to undo", systemImage: "checkmark.circle")
                .padding(12).background(.regularMaterial, in: RoundedRectangle(cornerRadius: 10))
        }
    }

    private var appearanceControls: some View {
        let contents = HStack(spacing: 12) {
            Label("Previewing \(model.appearanceTab.rawValue.lowercased())", systemImage: "eye")
                .lineLimit(1)
            Button("Cancel") { model.showTools = false }.keyboardShortcut(.cancelAction)
            Button("Apply", action: model.applyAppearancePreview)
                .disabled(!model.canApplyAppearance)
        }
        .padding(.vertical, 8).padding(.horizontal, 12)
        return floatingPill(contents)
    }

    private var signatureControls: some View {
        let buttons = HStack(spacing: 12) {
            Text("Drag to move or resize").foregroundStyle(.secondary)
            Button("Cancel") { model.signaturePlacement = nil }.keyboardShortcut(.cancelAction)
            Button("Place Signature") { Task { await model.placeSignature() } }.keyboardShortcut(.defaultAction)
        }
        .padding(8)
        .padding(.horizontal, 8)
        return floatingPill(buttons)
    }

    @ViewBuilder private func floatingPill<Content: View>(_ content: Content) -> some View {
        if #available(macOS 26, *), !reduceTransparency {
            content.glassEffect(.regular.interactive(), in: .capsule)
        } else {
            content.background {
                if reduceTransparency { Capsule().fill(Color(nsColor: .windowBackgroundColor)) }
                else { Capsule().fill(.regularMaterial) }
            }
        }
    }

    private var validPage: Int? {
        guard let count = model.info?.pageCount, let page = Int(pageNumber),
              page > 0, page <= Int(count) else { return nil }
        return page
    }

    @ViewBuilder
    private var startView: some View {
        if model.loading {
            ProgressView("Opening PDF…")
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else if model.passwordRequired {
            VStack(alignment: .leading, spacing: 14) {
                Image(systemName: "lock.doc").font(.largeTitle).foregroundStyle(.secondary)
                Text("This PDF is locked").font(.title2.weight(.semibold))
                Text(model.error ?? "Enter the document password to open it.")
                    .foregroundStyle(.secondary)
                SecureField("Password", text: $password)
                    .textFieldStyle(.roundedBorder)
                Button("Unlock") {
                    let entered = password
                    password = ""
                    model.open(password: entered)
                }
                .keyboardShortcut(.defaultAction)
                .disabled(password.isEmpty)
            }
            .frame(width: 285)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else if let error = model.error {
            ContentUnavailableView {
                Label("Couldn’t open PDF", systemImage: "doc.badge.exclamationmark")
            } description: {
                Text(error).textSelection(.enabled)
            } actions: {
                Button("Open Another PDF", action: openDocument)
                if model.source != nil { Button("Try to Repair…") { model.toolSheet = .repair } }
            }
        } else {
            ContentUnavailableView {
                Label("Sanson PDF", systemImage: "doc.text.magnifyingglass")
            } description: {
                Text("Open a PDF or drop it here to start reading.")
            } actions: {
                Button("Open PDF", action: openDocument)
                    .controlSize(.large)
                    .buttonStyle(.borderedProminent)
            }
        }
    }

    private func sidebar(_ document: DocumentInfo) -> some View {
        ScrollViewReader { proxy in
            List(selection: $model.selection) {
                ForEach(document.pageSizes.indices, id: \.self) { page in
                    ThumbnailCell(model: model, page: page, size: document.pageSizes[page])
                        .tag(page)
                        .id(page)
                }
            }
            .listStyle(.sidebar)
            .contextMenu(forSelectionType: Int.self) { selected in
                let pages = selected.sorted().map(UInt32.init)
                Button("Rotate Left") { model.apply(.rotate(pages: pages, degrees: -90)) }
                    .disabled(!model.canEdit || pages.isEmpty)
                Button("Rotate Right") { model.apply(.rotate(pages: pages, degrees: 90)) }
                    .disabled(!model.canEdit || pages.isEmpty)
                Button("Delete Pages", role: .destructive) { model.apply(.delete(pages: pages)) }
                    .disabled(!model.canEdit || pages.isEmpty || pages.count >= Int(document.pageCount))
                Divider()
                Button("Extract Pages…") { model.presentExtract(in: model.canvas?.window, pages: pages) }
                    .disabled(!model.canEdit || pages.isEmpty)
                Button("Insert PDF…") { model.presentInsert(in: model.canvas?.window) }
                    .disabled(!model.canEdit)
                if let page = selected.max(), selected.count == 1, page + 1 < Int(document.pageCount) {
                    Button("Split After This Page…") {
                        model.splitAfter = page
                        model.toolSheet = .split
                    }.disabled(!model.canEdit)
                }
            } primaryAction: { pages in
                if let page = pages.min() { model.command = .page(page) }
            }
            .onDeleteCommand {
                if model.canDelete { model.apply(.delete(pages: model.selectedPages)) }
            }
            .onChange(of: model.selection) {
                if model.selection.count == 1, let page = model.selection.first {
                    model.command = .page(page)
                }
            }
            .accessibilityLabel("Page thumbnails")
            .onChange(of: model.currentPage, initial: true) {
                proxy.scrollTo(model.currentPage)
            }
        }
    }

    @ViewBuilder
    private func controls(count: Int) -> some View {
        if #available(macOS 26, *), !reduceTransparency {
            GlassEffectContainer {
                controlContents(count: count)
                    .glassEffect(.regular.interactive(), in: .capsule)
            }
        } else {
            controlContents(count: count)
                .background {
                    if reduceTransparency {
                        Capsule().fill(Color(nsColor: .windowBackgroundColor))
                    } else {
                        Capsule().fill(.regularMaterial)
                    }
                }
                .overlay { Capsule().strokeBorder(.primary.opacity(0.12)) }
        }
    }

    private func controlContents(count: Int) -> some View {
        HStack(spacing: 8) {
            iconButton("Previous Page", icon: "chevron.left") {
                model.command = .page(model.currentPage - 1)
            }
            .disabled(model.currentPage == 0)
            Button {
                model.showPagePicker = true
            } label: {
                Text("\(model.currentPage + 1) / \(count)")
                    .monospacedDigit()
                    .padding(.horizontal, 4)
                    .frame(height: 28)
            }
            .help("Go to Page")
            .accessibilityLabel("Page \(model.currentPage + 1) of \(count), go to page")
            iconButton("Next Page", icon: "chevron.right") {
                model.command = .page(model.currentPage + 1)
            }
            .disabled(model.currentPage + 1 >= count)
            Divider().frame(height: 16)
            iconButton("Zoom Out", icon: "minus") { model.command = .zoomBy(1 / 1.2) }
                .disabled(model.zoom <= 0.25)
            Menu {
                Button("Actual Size") { model.command = .zoomTo(1) }
                Button("Fit Width") { model.command = .fitWidth }
                Button("Fit Page") { model.command = .fitPage }
            } label: {
                Text(model.zoom, format: .percent.precision(.fractionLength(0)))
                    .monospacedDigit()
            }
            .menuStyle(.borderlessButton)
            .menuIndicator(.hidden)
            .fixedSize()
            .accessibilityLabel("Zoom \(model.zoom.formatted(.percent.precision(.fractionLength(0))))")
            iconButton("Zoom In", icon: "plus") { model.command = .zoomBy(1.2) }
                .disabled(model.zoom >= 4)
        }
        .font(.callout.weight(.medium))
        .buttonStyle(.borderless)
        .padding(.horizontal, 10)
        .padding(.vertical, 5)
        .fixedSize()
    }

    private func iconButton(_ label: String, icon: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: icon)
                .frame(width: 26, height: 28)
                .contentShape(Rectangle())
        }
        .accessibilityLabel(label)
        .help(label)
    }

    private func openDocument() {
        NSDocumentController.shared.openDocument(nil)
    }
}

private struct ThumbnailCell: View {
    @AppStorage(Preferences.thumbnailWidth) private var thumbnailWidth = 110
    let model: ViewerModel
    let page: Int
    let size: PageSize
    @State private var image: CGImage?
    @State private var rowHeight: CGFloat = 0
    @State private var dropTargeted = false

    private var current: Bool { model.currentPage == page }

    var body: some View {
            VStack(spacing: 6) {
                Rectangle()
                    .fill(.white)
                    .overlay {
                        if let image {
                            Image(decorative: image, scale: 1).resizable()
                        }
                    }
                    .aspectRatio(CGFloat(size.widthPt / max(1, size.heightPt)), contentMode: .fit)
                    .frame(maxWidth: CGFloat(thumbnailWidth), maxHeight: CGFloat(thumbnailWidth + 18))
                    .shadow(color: .black.opacity(0.12), radius: 2, y: 1)
                Text("\(page + 1)")
                    .font(.caption.monospacedDigit().weight(current ? .semibold : .regular))
                    .foregroundStyle(current ? Color.accentColor : Color.secondary)
            }
            .padding(.vertical, 8)
            .frame(maxWidth: .infinity)
            .background(current ? Color.accentColor.opacity(0.12) : .clear, in: RoundedRectangle(cornerRadius: 9))
            .contentShape(Rectangle())
        .accessibilityLabel("Page \(page + 1)")
        .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { rowHeight = $0 }
        .overlay {
            if dropTargeted {
                RoundedRectangle(cornerRadius: 9).strokeBorder(Color.accentColor, lineWidth: 1)
                    .allowsHitTesting(false)
            }
        }
        .draggable("\(model.dragID):\(page)")
        .dropDestination(for: String.self) { items, location in
            guard let item = items.first, item.hasPrefix("\(model.dragID):"),
                  let dragged = Int(item.dropFirst(model.dragID.count + 1)),
                  let info = model.info,
                  info.pageSizes.indices.contains(dragged) else { return false }
            let target = location.y < rowHeight / 2 ? page : page + 1
            return model.reorder(dragged: dragged, before: target)
        } isTargeted: { targeted in
            dropTargeted = targeted && model.canEdit
        }
        .task(id: "\(model.info?.id ?? 0):\(model.pageRevision):\(model.fieldVersion(for: page))") {
            image = nil
            let loaded = await model.loadThumbnail(for: page)
            if !Task.isCancelled { image = loaded }
        }
        .onDisappear { image = nil }
    }
}
