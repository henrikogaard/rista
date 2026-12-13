import SwiftUI

/// Edit the original UTF-8 source, without a Markdown-to-rich-text round trip.
struct MarkdownEditor: UIViewRepresentable {
    @Binding var text: String
    @Binding var caret: Int
    let size: Int
    var tablet: TabletSelection? = nil
    @Environment(\.dynamicTypeSize) private var typeSize

    private static let paragraph: NSParagraphStyle = {
        let style = NSMutableParagraphStyle()
        style.lineHeightMultiple = 1.16
        return style
    }()

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeUIView(context: Context) -> UITextView {
        let view = UITextView()
        view.backgroundColor = .clear
        view.textColor = UIColor(named: "Ink")
        view.adjustsFontForContentSizeCategory = true
        view.smartDashesType = .no
        view.smartQuotesType = .no
        view.smartInsertDeleteType = .no
        view.autocorrectionType = .no
        view.keyboardDismissMode = .interactive
        view.contentInsetAdjustmentBehavior = .always
        view.textContainerInset = UIEdgeInsets(top: 18, left: 15, bottom: 24, right: 15)
        view.typingAttributes[.paragraphStyle] = Self.paragraph
        view.accessibilityLabel = String(localized: "Markdown source")
        view.delegate = context.coordinator
        return view
    }

    func updateUIView(_ view: UITextView, context: Context) {
        context.coordinator.editor = self
        context.coordinator.updating = true
        defer { context.coordinator.updating = false }
        if context.coordinator.size != size || context.coordinator.typeSize != typeSize {
            context.coordinator.size = size
            context.coordinator.typeSize = typeSize
            view.font = UIFontMetrics(forTextStyle: .body).scaledFont(for: .monospacedSystemFont(ofSize: CGFloat(size), weight: .regular))
        }
        let changed = !view.text.utf8.elementsEqual(text.utf8)
        if changed {
            view.text = text
            view.textStorage.addAttribute(.paragraphStyle, value: Self.paragraph,
                                          range: NSRange(location: 0, length: view.textStorage.length))
            view.selectedRange = NSRange(location: min(max(caret, 0), text.utf16.count), length: 0)
            if view.selectedRange.location == 0 {
                view.setContentOffset(CGPoint(x: 0, y: -view.adjustedContentInset.top), animated: false)
            } else {
                view.scrollRangeToVisible(view.selectedRange)
            }
        }
        tablet?.apply(to: view, changed: changed)
    }

    final class Coordinator: NSObject, UITextViewDelegate {
        var editor: MarkdownEditor
        var updating = false
        var size: Int?
        var typeSize: DynamicTypeSize?
        init(_ editor: MarkdownEditor) { self.editor = editor }

        func textViewDidBeginEditing(_ textView: UITextView) {
            editor.tablet?.activate()
        }

        func textViewDidChange(_ textView: UITextView) {
            if !updating { editor.text = textView.text }
        }

        func textViewDidChangeSelection(_ textView: UITextView) {
            if !updating, textView.selectedRange.location != NSNotFound {
                editor.caret = textView.selectedRange.location
                editor.tablet?.remember(textView.selectedRange)
            }
        }
    }
}
