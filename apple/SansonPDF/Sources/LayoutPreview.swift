import SansonCore
import SwiftUI

struct CropDraft: Equatable {
    var left: Float = 0
    var top: Float = 0
    var right: Float = 0
    var bottom: Float = 0
}

struct LayoutPreview: View {
    let tool: PdfTool
    let page: Int
    let pageCount: Int
    let scale: CGFloat
    let model: ViewerModel

    var body: some View {
        GeometryReader { proxy in
            switch tool {
            case let .watermark(text, size, opacity, angle):
                Text(text)
                    .font(.custom("Helvetica", size: max(1, CGFloat(min(500, size)) * scale)))
                    .foregroundStyle(Color.black.opacity(Double(max(0, min(1, opacity)))))
                    .rotationEffect(.degrees(Double(angle)))
                    .fixedSize()
                    .position(x: proxy.size.width / 2, y: proxy.size.height / 2)
            case let .pageNumbers(format, start, size, margin, position):
                let top = position == .topRight || position == .topCenter || position == .topLeft
                let right = position == .topRight || position == .bottomRight
                let left = position == .topLeft || position == .bottomLeft
                Text(format.replacingOccurrences(of: "{page}", with: "\(UInt64(start) + UInt64(page))")
                    .replacingOccurrences(of: "{total}", with: "\(pageCount)"))
                    .font(.custom("Helvetica", size: max(1, CGFloat(min(500, size)) * scale)))
                    .foregroundStyle(.black)
                    .padding(max(0, CGFloat(margin) * scale))
                    .frame(maxWidth: .infinity, maxHeight: .infinity,
                           alignment: Alignment(horizontal: right ? .trailing : left ? .leading : .center, vertical: top ? .top : .bottom))
            case .crop:
                CropPreview(model: model, size: proxy.size, scale: scale)
            default:
                EmptyView()
            }
        }
        .clipped()
    }
}

private struct CropPreview: View {
    @Bindable var model: ViewerModel
    let size: CGSize
    let scale: CGFloat
    @State private var startingValue: Float?

    var body: some View {
        let left = min(size.width, max(0, CGFloat(model.cropDraft.left) * scale))
        let right = max(left, size.width - max(0, CGFloat(model.cropDraft.right) * scale))
        let top = min(size.height, max(0, CGFloat(model.cropDraft.top) * scale))
        let bottom = max(top, size.height - max(0, CGFloat(model.cropDraft.bottom) * scale))
        let frame = CGRect(x: left, y: top, width: right - left, height: bottom - top)
        ZStack(alignment: .topLeading) {
            Path { path in
                path.addRect(CGRect(origin: .zero, size: size))
                path.addRect(frame)
            }
            .fill(.black.opacity(0.38), style: FillStyle(eoFill: true))
            Rectangle().strokeBorder(Color.accentColor, style: StrokeStyle(lineWidth: 1, dash: [4, 3]))
                .frame(width: frame.width, height: frame.height)
                .position(x: frame.midX, y: frame.midY)
            handle("Left margin", $model.cropDraft.left, opposing: model.cropDraft.right,
                   point: CGPoint(x: left, y: frame.midY), horizontal: true, sign: 1)
            handle("Right margin", $model.cropDraft.right, opposing: model.cropDraft.left,
                   point: CGPoint(x: right, y: frame.midY), horizontal: true, sign: -1)
            handle("Top margin", $model.cropDraft.top, opposing: model.cropDraft.bottom,
                   point: CGPoint(x: frame.midX, y: top), horizontal: false, sign: 1)
            handle("Bottom margin", $model.cropDraft.bottom, opposing: model.cropDraft.top,
                   point: CGPoint(x: frame.midX, y: bottom), horizontal: false, sign: -1)
        }
        .frame(width: size.width, height: size.height, alignment: .topLeading)
    }

    private func handle(_ name: String, _ margin: Binding<Float>, opposing: Float,
                        point: CGPoint, horizontal: Bool, sign: CGFloat) -> some View {
        let maximum = max(0, Float((horizontal ? size.width : size.height) / scale) - max(0, opposing) - 1)
        return Capsule().fill(Color.accentColor)
            .frame(width: horizontal ? 7 : 22, height: horizontal ? 22 : 7)
            .frame(width: 26, height: 26)
            .contentShape(Rectangle())
            .gesture(DragGesture(coordinateSpace: .global).onChanged { value in
                if startingValue == nil { startingValue = margin.wrappedValue }
                let delta = horizontal ? value.translation.width : value.translation.height
                margin.wrappedValue = min(maximum, max(0, (startingValue ?? 0) + Float(sign * delta / scale)))
            }.onEnded { _ in startingValue = nil })
            .accessibilityLabel(name)
            .accessibilityValue("\(Int(margin.wrappedValue)) points")
            .accessibilityAdjustableAction { direction in
                let step: Float = direction == .increment ? 1 : -1
                margin.wrappedValue = min(maximum, max(0, margin.wrappedValue + step))
            }
            .position(x: min(max(5, point.x), max(5, size.width - 5)),
                      y: min(max(5, point.y), max(5, size.height - 5)))
    }
}
