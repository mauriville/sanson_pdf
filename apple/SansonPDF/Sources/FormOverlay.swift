import AppKit
import SansonCore

extension FormField {
    var canFill: Bool {
        guard !readOnly else { return false }
        switch kind {
        case .text, .checkbox, .radioButton: return true
        case .comboBox, .listBox: return !options.isEmpty
        default: return false
        }
    }
}

@MainActor
final class FormOverlay: NSView, NSTextFieldDelegate, NSTextViewDelegate {
    private final class FieldButton: NSButton {
        override var acceptsFirstResponder: Bool { isEnabled }
    }

    private final class FieldPopup: NSPopUpButton {
        override var acceptsFirstResponder: Bool { isEnabled }
    }

    private struct Widget {
        var field: FormField
        let host: NSView
        let input: NSView
    }

    private weak var model: ViewerModel?
    private var widgets: [FieldId: Widget] = [:]
    private var pageZoom: CGFloat = 1

    init(model: ViewerModel) {
        self.model = model
        super.init(frame: .zero)
        autoresizingMask = [.width, .height]
    }

    required init?(coder: NSCoder) { nil }
    override var isFlipped: Bool { true }

    override func hitTest(_ point: NSPoint) -> NSView? {
        let hit = super.hitTest(point)
        return hit === self ? nil : hit
    }

    func update(fields: [FormField], zoom: CGFloat, highlight: Bool, enabled: Bool) {
        pageZoom = zoom
        let editable = fields.filter(\.canFill)
        let ids = Set(editable.map(\.id))
        for id in widgets.keys.filter({ !ids.contains($0) }) {
            widgets.removeValue(forKey: id)?.host.removeFromSuperview()
        }
        for field in editable {
            var widget = widgets[field.id] ?? makeWidget(field)
            widget.field = field
            widgets[field.id] = widget
            update(widget, highlight: highlight, enabled: enabled)
        }
    }

    var focusedField: FieldId? {
        guard let responder = window?.firstResponder as? NSView else { return nil }
        return widgets.values.first {
            responder === $0.input || responder.isDescendant(of: $0.input)
                || ($0.input as? NSTextField)?.currentEditor() === responder
        }?.field.id
    }

    func containsFocus() -> Bool { focusedField != nil }

    func focus(_ field: FieldId) -> Bool {
        guard let input = widgets[field]?.input else { return false }
        return window?.makeFirstResponder(input) == true
    }

    private func makeWidget(_ field: FormField) -> Widget {
        let host = NSView()
        host.wantsLayer = true
        host.layer?.masksToBounds = true
        host.layer?.cornerRadius = 2
        host.layer?.backgroundColor = NSColor.white.cgColor
        let input: NSView
        switch field.kind {
        case .text where field.multiline && !field.password:
            let scroll = NSScrollView()
            scroll.autoresizingMask = [.width, .height]
            scroll.borderType = .noBorder
            scroll.drawsBackground = false
            let text = NSTextView()
            text.isRichText = false
            text.allowsUndo = true
            text.drawsBackground = false
            text.textColor = .black
            text.isVerticallyResizable = true
            text.autoresizingMask = [.width]
            text.textContainer?.widthTracksTextView = true
            scroll.documentView = text
            text.delegate = self
            host.addSubview(scroll)
            input = text
        case .text:
            let text = field.password ? NSSecureTextField() : NSTextField()
            text.delegate = self
            text.isBordered = false
            text.drawsBackground = false
            text.textColor = .black
            host.addSubview(text)
            input = text
        case .checkbox, .radioButton:
            let button = FieldButton(frame: .zero)
            button.title = ""
            button.target = self
            button.action = #selector(clicked(_:))
            button.setButtonType(field.kind == .checkbox ? .switch : .radio)
            host.addSubview(button)
            input = button
        default:
            let popup = FieldPopup(frame: .zero, pullsDown: false)
            popup.target = self
            popup.action = #selector(clicked(_:))
            popup.bezelStyle = .regularSquare
            host.addSubview(popup)
            input = popup
        }
        input.setAccessibilityLabel(field.required ? "\(field.name), required" : field.name)
        input.toolTip = field.name
        addSubview(host)
        return Widget(field: field, host: host, input: input)
    }

    private func update(_ widget: Widget, highlight: Bool, enabled: Bool) {
        let field = widget.field
        let box = field.bounds
        let frame = CGRect(x: CGFloat(box.left) * pageZoom, y: CGFloat(box.top) * pageZoom,
                                   width: CGFloat(box.right - box.left) * pageZoom,
                                   height: CGFloat(box.bottom - box.top) * pageZoom).intersection(bounds)
        widget.host.isHidden = frame.isEmpty || frame.isNull
        widget.host.frame = widget.host.isHidden ? .zero : frame
        widget.host.layer?.borderWidth = highlight ? 1 : 0
        widget.host.layer?.borderColor = NSColor.controlAccentColor.withAlphaComponent(field.required ? 0.85 : 0.45).cgColor
        widget.host.layer?.backgroundColor = (highlight
            ? NSColor.white.blended(withFraction: 0.10, of: .controlAccentColor) ?? .white
            : .white).cgColor
        let slot = widget.host.bounds.insetBy(dx: 2, dy: 1)
        let font = NSFont.systemFont(ofSize: max(7, min(24, 12 * pageZoom)))
        if let text = widget.input as? NSTextField {
            text.isEnabled = enabled
            text.font = font
            text.frame = slot
            if text.currentEditor() == nil { text.stringValue = field.value }
        } else if let text = widget.input as? NSTextView, let scroll = text.enclosingScrollView {
            text.isEditable = enabled
            text.font = font
            scroll.frame = slot
            if window?.firstResponder !== text, text.string != field.value { text.string = field.value }
        } else if let popup = widget.input as? NSPopUpButton {
            popup.isEnabled = enabled
            popup.frame = slot
            if popup.itemTitles != field.options.map(\.label) {
                popup.removeAllItems()
                for option in field.options { popup.menu?.addItem(withTitle: option.label, action: nil, keyEquivalent: "") }
            }
            popup.selectItem(at: field.options.firstIndex(where: \.selected) ?? -1)
        } else if let button = widget.input as? NSButton {
            button.isEnabled = enabled
            button.state = field.checked ? .on : .off
            let fitting = button.fittingSize
            button.frame = CGRect(x: slot.midX - fitting.width / 2, y: slot.midY - fitting.height / 2,
                                  width: fitting.width, height: fitting.height)
        }
    }

    private func field(for input: AnyObject?) -> FormField? {
        widgets.values.first { $0.input === input }?.field
    }

    @objc private func clicked(_ sender: NSControl) {
        guard let field = field(for: sender) else { return }
        if let popup = sender as? NSPopUpButton, popup.indexOfSelectedItem >= 0 {
            model?.submitField(field.id, value: .selected(index: UInt32(popup.indexOfSelectedItem)))
        } else if let button = sender as? NSButton {
            let checked = field.kind == .radioButton || button.state == .on
            model?.submitField(field.id, value: .checked(value: checked))
        }
    }

    private func commitText(_ input: AnyObject?, value: String) {
        guard let field = field(for: input), value != field.value else { return }
        model?.submitField(field.id, value: .text(value: value))
    }

    func controlTextDidEndEditing(_ notification: Notification) {
        guard let input = notification.object as? NSTextField else { return }
        commitText(input, value: input.stringValue)
    }

    func textDidEndEditing(_ notification: Notification) {
        guard let input = notification.object as? NSTextView else { return }
        commitText(input, value: input.string)
    }

    private func navigate(_ selector: Selector, input: AnyObject) -> Bool {
        guard let field = field(for: input) else { return false }
        switch selector {
        case #selector(NSResponder.insertTab(_:)): model?.canvas?.focusField(after: field.id, offset: 1)
        case #selector(NSResponder.insertBacktab(_:)): model?.canvas?.focusField(after: field.id, offset: -1)
        default: return false
        }
        return true
    }

    func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        if selector == #selector(NSResponder.insertNewline(_:)) {
            model?.canvas?.finishFormEditing()
            return true
        }
        return navigate(selector, input: control)
    }

    func textView(_ textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        navigate(selector, input: textView)
    }
}
