import AppKit
import SwiftUI
import UniformTypeIdentifiers

enum Preferences {
    static let fitWidth = "DefaultFitWidth"
    static let highlight = "DefaultHighlightFields"
    static let thumbnailWidth = "ThumbnailWidth"
    static let signatureFolder = "SignatureFolder"
    static let positions = "DocumentViewPositions"
    static let viewerWindowSize = "ViewerWindowSize"
}

struct PreferencesView: View {
    @AppStorage(Preferences.fitWidth) private var fit = true
    @AppStorage(Preferences.highlight) private var highlight = true
    @AppStorage(Preferences.thumbnailWidth) private var thumbnail = 110
    @AppStorage(Preferences.signatureFolder) private var signatureFolder = ""
    @State private var choosing = false
    @State private var isDefaultPDFApp = false
    @State private var settingDefault = false
    @State private var defaultAppError: String?

    var body: some View {
        Form {
            LabeledContent("Default PDF app") {
                if isDefaultPDFApp {
                    Label("Sanson PDF is the default", systemImage: "checkmark")
                } else {
                    Button("Make Default…", action: makeDefault)
                        .disabled(settingDefault)
                }
            }
            if let defaultAppError {
                Text(defaultAppError)
                    .font(.footnote)
                    .foregroundStyle(.red)
            }
            Picker("Default zoom", selection: $fit) {
                Text("Fit Width").tag(true)
                Text("Actual Size").tag(false)
            }
            Toggle("Highlight form fields", isOn: $highlight)
            Picker("Thumbnail size", selection: $thumbnail) {
                Text("Small").tag(80)
                Text("Medium").tag(110)
                Text("Large").tag(140)
            }
            LabeledContent("Signature library") {
                VStack(alignment: .leading) {
                    Text(signatureFolder.isEmpty ? "Application Support" : signatureFolder)
                        .lineLimit(2).truncationMode(.middle)
                    HStack {
                        Button("Choose Folder…") { choosing = true }
                        if !signatureFolder.isEmpty { Button("Use Default") { signatureFolder = "" } }
                    }
                }
            }
        }
        .formStyle(.grouped)
        .frame(width: 440)
        .onAppear(perform: refreshDefaultPDFApp)
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            refreshDefaultPDFApp()
        }
        .fileImporter(isPresented: $choosing, allowedContentTypes: [.folder]) { result in
            if case let .success(url) = result { signatureFolder = url.path }
        }
    }

    private func refreshDefaultPDFApp() {
        let current = NSWorkspace.shared.urlForApplication(toOpen: .pdf)
        isDefaultPDFApp = current?.resolvingSymlinksInPath() == Bundle.main.bundleURL.resolvingSymlinksInPath()
        if isDefaultPDFApp { defaultAppError = nil }
    }

    private func makeDefault() {
        settingDefault = true
        defaultAppError = nil
        Task { @MainActor in
            defer {
                settingDefault = false
                refreshDefaultPDFApp()
            }
            do {
                try await NSWorkspace.shared.setDefaultApplication(at: Bundle.main.bundleURL, toOpen: UTType.pdf)
            } catch {
                defaultAppError = error.localizedDescription
            }
        }
    }
}
