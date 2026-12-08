import AppKit
import SwiftUI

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
        app.addItem(.separator())
        app.addItem(withTitle: "Quit Sanson PDF", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")

        let file = addMenu("File", to: bar)
        file.addItem(withTitle: "Open…", action: #selector(NSDocumentController.openDocument(_:)), keyEquivalent: "o")
            .target = NSDocumentController.shared
        let recent = addMenu("Open Recent", to: file)
        recent.delegate = delegate
        file.addItem(.separator())
        file.addItem(withTitle: "Close", action: #selector(NSWindow.performClose(_:)), keyEquivalent: "w")

        let view = addMenu("View", to: bar)
        view.addItem(withTitle: "Zoom In", action: #selector(ViewerWindow.zoomIn(_:)), keyEquivalent: "+")
        view.addItem(withTitle: "Zoom Out", action: #selector(ViewerWindow.zoomOut(_:)), keyEquivalent: "-")
        view.addItem(withTitle: "Actual Size", action: #selector(ViewerWindow.actualSize(_:)), keyEquivalent: "0")
        view.addItem(withTitle: "Fit Width", action: #selector(ViewerWindow.fitWidth(_:)), keyEquivalent: "")
        view.addItem(withTitle: "Fit Page", action: #selector(ViewerWindow.fitPage(_:)), keyEquivalent: "")
        let jump = view.addItem(withTitle: "Go to Page…", action: #selector(ViewerWindow.goToPage(_:)), keyEquivalent: "g")
        jump.keyEquivalentModifierMask = [.command, .option]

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
private final class AppDelegate: NSObject, NSApplicationDelegate, NSMenuDelegate {
    func applicationShouldOpenUntitledFile(_ sender: NSApplication) -> Bool { true }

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

@MainActor
func openPDF(at url: URL) {
    NSDocumentController.shared.openDocument(withContentsOf: url, display: true) { _, _, error in
        if let error { NSApplication.shared.presentError(error) }
    }
}

@MainActor
final class ViewerWindow: NSWindow {
    let model: ViewerModel

    init(model: ViewerModel) {
        self.model = model
        super.init(contentRect: NSRect(x: 0, y: 0, width: 1050, height: 760),
                   styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
                   backing: .buffered, defer: false)
        minSize = NSSize(width: 560, height: 400)
        tabbingIdentifier = "SansonPDF"
        tabbingMode = .preferred
        toolbarStyle = .unified
        contentViewController = NSHostingController(rootView: ViewerView(model: model))
        center()
    }

    @objc func zoomIn(_ sender: Any?) { model.command = .zoomBy(1.2) }
    @objc func zoomOut(_ sender: Any?) { model.command = .zoomBy(1 / 1.2) }
    @objc func actualSize(_ sender: Any?) { model.command = .zoomTo(1) }
    @objc func fitWidth(_ sender: Any?) { model.command = .fitWidth }
    @objc func fitPage(_ sender: Any?) { model.command = .fitPage }
    @objc func goToPage(_ sender: Any?) { model.showPagePicker = model.info != nil }
}
