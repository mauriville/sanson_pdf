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
                    PageCanvas(model: model, document: document)
                        .overlay(alignment: .bottom) {
                            controls(count: Int(document.pageCount))
                                .padding(.bottom, 18)
                        }
                }
                .navigationSplitViewStyle(.balanced)
            } else {
                startView
            }
        }
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                Button(action: openDocument) { Label("Open PDF", systemImage: "folder") }
                    .help("Open PDF")
            }
        }
        .dropDestination(for: URL.self) { urls, _ in
            let files = urls.filter { $0.isFileURL && $0.pathExtension.lowercased() == "pdf" }
            for file in files { openPDF(at: file) }
            return !files.isEmpty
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
            ScrollView {
                LazyVStack(spacing: 8) {
                    ForEach(document.pageSizes.indices, id: \.self) { page in
                        ThumbnailCell(model: model, page: page, size: document.pageSizes[page])
                            .id(page)
                    }
                }
                .padding(10)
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
    let model: ViewerModel
    let page: Int
    let size: PageSize
    @State private var image: CGImage?

    private var selected: Bool { model.currentPage == page }

    var body: some View {
        Button {
            model.command = .page(page)
        } label: {
            VStack(spacing: 6) {
                Rectangle()
                    .fill(.white)
                    .overlay {
                        if let image {
                            Image(decorative: image, scale: 1).resizable()
                        }
                    }
                    .aspectRatio(CGFloat(size.widthPt / max(1, size.heightPt)), contentMode: .fit)
                    .frame(maxWidth: 110, maxHeight: 128)
                    .shadow(color: .black.opacity(0.12), radius: 2, y: 1)
                Text("\(page + 1)")
                    .font(.caption.monospacedDigit().weight(selected ? .semibold : .regular))
                    .foregroundStyle(selected ? Color.accentColor : Color.secondary)
            }
            .padding(.vertical, 8)
            .frame(maxWidth: .infinity)
            .background(selected ? Color.accentColor.opacity(0.14) : .clear, in: RoundedRectangle(cornerRadius: 9))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Page \(page + 1)")
        .accessibilityAddTraits(selected ? .isSelected : [])
        .task {
            let loaded = await model.loadThumbnail(for: page)
            if !Task.isCancelled { image = loaded }
        }
        .onDisappear { image = nil }
    }
}
