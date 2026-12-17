import AppKit
import SwiftUI
import UniformTypeIdentifiers

@main
enum SansonApp {
    @MainActor
    static func main() {
        let app = NSApplication.shared
        let delegate = AppDelegate()
        app.setActivationPolicy(.regular)
        app.delegate = delegate
        app.mainMenu = makeMenu(delegate: delegate)
        withExtendedLifetime(delegate) { app.run() }
    }

    private static func makeMenu(delegate: AppDelegate) -> NSMenu {
        let bar = NSMenu()
        let app = addMenu("Sanson PDF", to: bar)
        app.addItem(withTitle: "About Sanson PDF", action: #selector(NSApplication.orderFrontStandardAboutPanel(_:)), keyEquivalent: "")
        app.addItem(withTitle: "Settings…", action: #selector(AppDelegate.showSettings(_:)), keyEquivalent: ",").target = delegate
        app.addItem(.separator())
        app.addItem(withTitle: "Quit Sanson PDF", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")

        let file = addMenu("File", to: bar)
        file.addItem(withTitle: "Open…", action: #selector(NSDocumentController.openDocument(_:)), keyEquivalent: "o")
            .target = NSDocumentController.shared
        file.addItem(withTitle: "Standalone Tools…", action: #selector(AppDelegate.showStandaloneTools(_:)), keyEquivalent: "").target = delegate
        file.addItem(withTitle: "New from Images…", action: #selector(AppDelegate.newFromImages(_:)), keyEquivalent: "").target = delegate
        file.addItem(withTitle: "Export As…", action: #selector(ViewerWindow.exportPDF(_:)), keyEquivalent: "")
        file.addItem(withTitle: "Password Protect…", action: #selector(ViewerWindow.protectPDF(_:)), keyEquivalent: "")
        file.addItem(withTitle: "Remove Password…", action: #selector(ViewerWindow.unlockPDF(_:)), keyEquivalent: "")
        file.addItem(withTitle: "Repair PDF…", action: #selector(ViewerWindow.repairPDF(_:)), keyEquivalent: "")
        let recent = addMenu("Open Recent", to: file)
        recent.delegate = delegate
        file.addItem(.separator())
        file.addItem(withTitle: "Save", action: #selector(ViewerWindow.savePDF(_:)), keyEquivalent: "s")
        let saveAs = file.addItem(withTitle: "Save As…", action: #selector(ViewerWindow.savePDFAs(_:)), keyEquivalent: "s")
        saveAs.keyEquivalentModifierMask = [.command, .shift]
        file.addItem(withTitle: "Duplicate", action: #selector(ViewerWindow.duplicatePDF(_:)), keyEquivalent: "")
        file.addItem(withTitle: "Revert to Saved…", action: #selector(ViewerWindow.revertPDF(_:)), keyEquivalent: "")
        file.addItem(.separator())
        file.addItem(withTitle: "Close", action: #selector(NSWindow.performClose(_:)), keyEquivalent: "w")

        let edit = addMenu("Edit", to: bar)
        edit.addItem(withTitle: "Undo", action: #selector(ViewerWindow.undoPageEdit(_:)), keyEquivalent: "z")
        let redo = edit.addItem(withTitle: "Redo", action: #selector(ViewerWindow.redoPageEdit(_:)), keyEquivalent: "z")
        redo.keyEquivalentModifierMask = [.command, .shift]

        let page = addMenu("Page", to: bar)
        page.addItem(withTitle: "Rotate Left", action: #selector(ViewerWindow.rotateLeft(_:)), keyEquivalent: "[")
        page.addItem(withTitle: "Rotate Right", action: #selector(ViewerWindow.rotateRight(_:)), keyEquivalent: "]")
        page.addItem(withTitle: "Delete Pages", action: #selector(ViewerWindow.deletePages(_:)), keyEquivalent: "")
        page.addItem(.separator())
        page.addItem(withTitle: "Extract Pages…", action: #selector(ViewerWindow.extractPages(_:)), keyEquivalent: "")
        page.addItem(withTitle: "Insert PDF…", action: #selector(ViewerWindow.insertPDF(_:)), keyEquivalent: "")
        page.addItem(withTitle: "Split Document…", action: #selector(ViewerWindow.splitPDF(_:)), keyEquivalent: "")

        let view = addMenu("View", to: bar)
        view.addItem(withTitle: "Zoom In", action: #selector(ViewerWindow.zoomIn(_:)), keyEquivalent: "+")
        view.addItem(withTitle: "Zoom Out", action: #selector(ViewerWindow.zoomOut(_:)), keyEquivalent: "-")
        view.addItem(withTitle: "Actual Size", action: #selector(ViewerWindow.actualSize(_:)), keyEquivalent: "0")
        view.addItem(withTitle: "Fit Width", action: #selector(ViewerWindow.fitWidth(_:)), keyEquivalent: "")
        view.addItem(withTitle: "Fit Page", action: #selector(ViewerWindow.fitPage(_:)), keyEquivalent: "")
        let jump = view.addItem(withTitle: "Go to Page…", action: #selector(ViewerWindow.goToPage(_:)), keyEquivalent: "g")
        jump.keyEquivalentModifierMask = [.command, .option]
        view.addItem(withTitle: "Highlight Fields", action: #selector(ViewerWindow.toggleFieldHighlights(_:)), keyEquivalent: "")
        let tools = view.addItem(withTitle: "Page Appearance", action: #selector(ViewerWindow.toggleTools(_:)), keyEquivalent: "i")
        tools.keyEquivalentModifierMask = [.command, .option]

        let form = addMenu("Form", to: bar)
        form.addItem(withTitle: "Flatten Form…", action: #selector(ViewerWindow.flattenForm(_:)), keyEquivalent: "")
        form.addItem(withTitle: "Signatures…", action: #selector(ViewerWindow.showSignatures(_:)), keyEquivalent: "")

        let window = addMenu("Window", to: bar)
        window.addItem(withTitle: "Minimize", action: #selector(NSWindow.performMiniaturize(_:)), keyEquivalent: "m")
        window.addItem(withTitle: "Merge All Windows", action: #selector(NSWindow.mergeAllWindows(_:)), keyEquivalent: "")
        NSApplication.shared.windowsMenu = window
        return bar
    }

    private static func addMenu(_ title: String, to parent: NSMenu) -> NSMenu {
        let item = NSMenuItem(title: title, action: nil, keyEquivalent: "")
        let menu = NSMenu(title: title)
        item.submenu = menu
        parent.addItem(item)
        return menu
    }
}

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate, NSMenuDelegate {
    private var openPanel: NSOpenPanel?
    private var preferencesWindow: NSWindow?
    private var standaloneWindow: ViewerWindow?

    @objc func showSettings(_ sender: Any?) {
        if preferencesWindow == nil {
            let window = NSWindow(contentViewController: NSHostingController(rootView: PreferencesView()))
            window.title = "Sanson PDF Settings"
            window.styleMask = [.titled, .closable]
            window.isReleasedWhenClosed = false
            window.center()
            preferencesWindow = window
        }
        preferencesWindow?.makeKeyAndOrderFront(nil)
    }

    @objc func showStandaloneTools(_ sender: Any?) {
        showToolWindow(.standalone)
    }

    @objc func newFromImages(_ sender: Any?) {
        showToolWindow(.create, images: [])
    }

    func importImages(_ urls: [URL]) {
        showToolWindow(.create, images: urls)
    }

    func application(_ application: NSApplication, open urls: [URL]) {
        let images = urls.filter(isSupportedToolImage)
        for url in urls where url.pathExtension.lowercased() == "pdf" { openPDF(at: url) }
        if !images.isEmpty { importImages(images) }
    }

    private func showToolWindow(_ tool: ToolsInspector.Tool, images: [URL] = []) {
        if standaloneWindow == nil {
            let window = ViewerWindow(model: ViewerModel(source: nil))
            window.title = "Sanson PDF Tools"
            window.isReleasedWhenClosed = false
            standaloneWindow = window
        }
        standaloneWindow?.makeKeyAndOrderFront(nil)
        standaloneWindow?.model.importedImages = images
        standaloneWindow?.model.toolSheet = tool
    }

    func applicationShouldOpenUntitledFile(_ sender: NSApplication) -> Bool { true }

    func applicationOpenUntitledFile(_ sender: NSApplication) -> Bool {
        showOpenPanel()
        return true
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows: Bool) -> Bool {
        guard !hasVisibleWindows else { return true }
        showOpenPanel()
        return false
    }

    private func showOpenPanel() {
        if let openPanel {
            openPanel.makeKeyAndOrderFront(nil)
            return
        }
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.pdf]
        panel.allowsMultipleSelection = true
        openPanel = panel
        panel.begin { [weak self, weak panel] response in
            self?.openPanel = nil
            guard response == .OK, let panel else { return }
            for url in panel.urls { openPDF(at: url) }
        }
    }

    func menuNeedsUpdate(_ menu: NSMenu) {
        menu.removeAllItems()
        let controller = NSDocumentController.shared
        for url in controller.recentDocumentURLs {
            let item = menu.addItem(withTitle: url.lastPathComponent, action: #selector(openRecent(_:)), keyEquivalent: "")
            item.representedObject = url
            item.toolTip = url.path
            item.target = self
        }
        if menu.numberOfItems > 0 { menu.addItem(.separator()) }
        menu.addItem(withTitle: "Clear Menu", action: #selector(NSDocumentController.clearRecentDocuments(_:)), keyEquivalent: "")
            .target = controller
    }

    @objc private func openRecent(_ item: NSMenuItem) {
        if let url = item.representedObject as? URL { openPDF(at: url) }
    }
}

func isSupportedToolImage(_ url: URL) -> Bool {
    guard url.isFileURL, let type = UTType(filenameExtension: url.pathExtension) else { return false }
    return [.png, .jpeg, .tiff, .gif, .webP, .bmp].contains(type)
}

@MainActor
func openPDF(at url: URL) {
    NSDocumentController.shared.openDocument(withContentsOf: url, display: true) { _, _, error in
        if let error { NSApplication.shared.presentError(error) }
    }
}

@MainActor
final class ViewerWindow: NSWindow {
    let model: ViewerModel
    private var document: NSDocument? { windowController?.document as? NSDocument }

    init(model: ViewerModel, remembersSize: Bool = false) {
        self.model = model
        super.init(contentRect: NSRect(x: 0, y: 0, width: 1050, height: 760),
                   styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
                   backing: .buffered, defer: false)
        minSize = NSSize(width: 560, height: 400)
        tabbingIdentifier = "SansonPDF"
        tabbingMode = .preferred
        toolbarStyle = .unified
        let hostingController = NSHostingController(rootView: ViewerView(model: model))
        hostingController.sizingOptions = []
        contentViewController = hostingController

        let previousWindow = NSApplication.shared.orderedWindows
            .compactMap { $0 as? ViewerWindow }
            .first { $0.isVisible && $0.document != nil }
        if let screen = previousWindow?.screen ?? NSScreen.main {
            let visible = screen.visibleFrame
            let defaultSize = NSSize(width: min(1600, max(900, visible.width * 0.75)),
                                     height: max(650, visible.height * 0.9))
            let savedSize = remembersSize
                ? UserDefaults.standard.string(forKey: Preferences.viewerWindowSize).map(NSSizeFromString)
                : nil
            let preferred = savedSize ?? defaultSize
            let width = min(visible.width, max(minSize.width, preferred.width))
            let height = min(visible.height, max(minSize.height, preferred.height))
            var origin = NSPoint(x: visible.midX - width / 2, y: visible.midY - height / 2)
            if remembersSize, let previousWindow, !previousWindow.styleMask.contains(.fullScreen) {
                let previous = previousWindow.frame
                let offset = NSPoint(x: previous.minX + 24, y: previous.maxY - height - 24)
                if visible.contains(NSRect(origin: offset, size: NSSize(width: width, height: height))) {
                    origin = offset
                }
            }
            setFrame(NSRect(x: origin.x, y: origin.y, width: width, height: height), display: false)
        } else {
            center()
        }
        if remembersSize {
            NotificationCenter.default.addObserver(self, selector: #selector(rememberWindowSize(_:)),
                                                   name: NSWindow.didEndLiveResizeNotification, object: self)
        }
    }

    @objc private func rememberWindowSize(_ notification: Notification) {
        guard !styleMask.contains(.fullScreen) else { return }
        UserDefaults.standard.set(NSStringFromSize(frame.size), forKey: Preferences.viewerWindowSize)
    }

    @objc func zoomIn(_ sender: Any?) { model.command = .zoomBy(1.2) }
    @objc func zoomOut(_ sender: Any?) { model.command = .zoomBy(1 / 1.2) }
    @objc func actualSize(_ sender: Any?) { model.command = .zoomTo(1) }
    @objc func fitWidth(_ sender: Any?) { model.command = .fitWidth }
    @objc func fitPage(_ sender: Any?) { model.command = .fitPage }
    @objc func goToPage(_ sender: Any?) { model.showPagePicker = model.info != nil }
    @objc func toggleFieldHighlights(_ sender: Any?) { model.highlightFields.toggle() }
    @objc func toggleTools(_ sender: Any?) { model.showTools.toggle() }
    @objc func exportPDF(_ sender: Any?) { model.toolSheet = .export }
    @objc func protectPDF(_ sender: Any?) { model.toolSheet = .protect }
    @objc func unlockPDF(_ sender: Any?) { model.toolSheet = .unlock }
    @objc func repairPDF(_ sender: Any?) { model.toolSheet = .repair }
    @objc func splitPDF(_ sender: Any?) { model.toolSheet = .split }
    @objc func showSignatures(_ sender: Any?) { if model.canEdit { model.showSignatures = true } }
    @objc func flattenForm(_ sender: Any?) {
        guard model.canFill, !model.fields.isEmpty else { return }
        model.canvas?.finishFormEditing()
        let alert = NSAlert()
        alert.messageText = "Flatten this form?"
        alert.informativeText = "Fields and other annotations on form pages become part of the page. You can undo this before closing the PDF."
        alert.addButton(withTitle: "Flatten")
        alert.addButton(withTitle: "Cancel").keyEquivalent = "\u{1b}"
        alert.beginSheetModal(for: self) { [weak model] response in
            if response == .alertFirstButtonReturn { model?.flattenForms() }
        }
    }

    override func sendEvent(_ event: NSEvent) {
        if event.type == .keyDown, model.showTools, attachedSheet == nil,
           event.modifierFlags.intersection([.command, .shift, .option, .control]) == .command,
           let key = event.charactersIgnoringModifiers, selectAppearanceTab(key) {
            return
        }
        if event.type == .keyDown, event.keyCode == 48,
           event.modifierFlags.intersection([.command, .control, .option]).isEmpty,
           model.canvas?.moveFieldFocus(backwards: event.modifierFlags.contains(.shift)) == true {
            return
        }
        super.sendEvent(event)
    }

    private func selectAppearanceTab(_ key: String) -> Bool {
        switch key {
        case "1": model.appearanceTab = .watermark
        case "2": model.appearanceTab = .numbers
        case "3": model.appearanceTab = .crop
        default: return false
        }
        return true
    }
    @objc func rotateLeft(_ sender: Any?) { model.apply(.rotate(pages: model.selectedPages, degrees: -90)) }
    @objc func rotateRight(_ sender: Any?) { model.apply(.rotate(pages: model.selectedPages, degrees: 90)) }
    @objc func deletePages(_ sender: Any?) {
        guard model.canDelete else { return }
        model.apply(.delete(pages: model.selectedPages))
    }
    @objc func insertPDF(_ sender: Any?) { model.presentInsert(in: self) }
    @objc func extractPages(_ sender: Any?) { model.presentExtract(in: self) }
    @objc func savePDF(_ sender: Any?) { document?.save(sender) }
    @objc func savePDFAs(_ sender: Any?) { document?.saveAs(sender) }
    @objc func duplicatePDF(_ sender: Any?) {
        Task {
            if await model.settleFormEdits(), model.canEdit { document?.duplicate(sender) }
        }
    }
    @objc func undoPageEdit(_ sender: Any?) { document?.undoManager?.undo() }
    @objc func redoPageEdit(_ sender: Any?) { document?.undoManager?.redo() }
    @objc func revertPDF(_ sender: Any?) {
        guard model.canEdit, model.info?.dirty == true, let url = document?.fileURL else { return }
        let alert = NSAlert()
        alert.messageText = "Revert to the saved PDF?"
        alert.informativeText = "Unsaved page edits and undo history will be discarded."
        alert.addButton(withTitle: "Revert").hasDestructiveAction = true
        alert.addButton(withTitle: "Cancel").keyEquivalent = "\u{1b}"
        alert.beginSheetModal(for: self) { [weak model, weak document] response in
            guard response == .alertFirstButtonReturn else { return }
            model?.revert(to: url) {
                document?.fileModificationDate = try? url.resourceValues(
                    forKeys: [.contentModificationDateKey]
                ).contentModificationDate
            }
        }
    }

    override func validateMenuItem(_ item: NSMenuItem) -> Bool {
        switch item.action {
        case #selector(undoPageEdit(_:)):
            item.title = document?.undoManager?.undoMenuItemTitle ?? "Undo"
            return document?.undoManager?.canUndo == true
        case #selector(redoPageEdit(_:)):
            item.title = document?.undoManager?.redoMenuItemTitle ?? "Redo"
            return document?.undoManager?.canRedo == true
        case #selector(deletePages(_:)): return model.canDelete
        case #selector(rotateLeft(_:)), #selector(rotateRight(_:)),
             #selector(insertPDF(_:)), #selector(extractPages(_:)),
             #selector(savePDFAs(_:)), #selector(duplicatePDF(_:)): return model.canEdit
        case #selector(savePDF(_:)): return model.canFill
        case #selector(toggleFieldHighlights(_:)):
            item.state = model.highlightFields ? .on : .off
            return model.fields.contains(where: \.canFill)
        case #selector(flattenForm(_:)): return model.canFill && !model.fields.isEmpty
        case #selector(showSignatures(_:)): return model.canEdit
        case #selector(exportPDF(_:)), #selector(protectPDF(_:)), #selector(splitPDF(_:)),
             #selector(toggleTools(_:)): return model.canEdit
        case #selector(unlockPDF(_:)): return model.info?.encrypted == true
        case #selector(repairPDF(_:)): return true
        case #selector(revertPDF(_:)): return model.canEdit && model.info?.dirty == true
        default: return super.validateMenuItem(item)
        }
    }
}
