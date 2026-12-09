import SwiftUI

enum Preferences {
    static let fitWidth = "DefaultFitWidth"
    static let highlight = "DefaultHighlightFields"
    static let thumbnailWidth = "ThumbnailWidth"
    static let signatureFolder = "SignatureFolder"
    static let positions = "DocumentViewPositions"
}

struct PreferencesView: View {
    @AppStorage(Preferences.fitWidth) private var fit = true
    @AppStorage(Preferences.highlight) private var highlight = true
    @AppStorage(Preferences.thumbnailWidth) private var thumbnail = 110
    @AppStorage(Preferences.signatureFolder) private var signatureFolder = ""
    @State private var choosing = false
    var body: some View {
        Form {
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
        .fileImporter(isPresented: $choosing, allowedContentTypes: [.folder]) { result in
            if case let .success(url) = result { signatureFolder = url.path }
        }
    }
}
