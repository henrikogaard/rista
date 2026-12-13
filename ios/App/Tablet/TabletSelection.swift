import SwiftUI

@MainActor
struct TabletSelection {
    let workspace: Workspace
    let path: String

    func activate() {
        if workspace.session.layout.selected != path, workspace.session.layout.visible(split: true).contains(path) {
            workspace.session.layout.open(path)
        }
    }

    func remember(_ range: NSRange) {
        if workspace.session.layout.selections[path] != range {
            workspace.session.layout.selections[path] = range
        }
    }

    func apply(to view: UITextView, changed: Bool) {
        if view.isFirstResponder, workspace.session.layout.selected != path {
            DispatchQueue.main.async { [weak view] in
                if workspace.session.layout.selected != path { view?.resignFirstResponder() }
            }
        }
        let focus = workspace.tablet.focus
        let requested = focus?.path == path && workspace.session.layout.selected == path
        if (changed || requested), let range = workspace.session.layout.selections[path],
           Range(range, in: view.text) != nil {
            view.selectedRange = range
            view.scrollRangeToVisible(range)
        }
        guard requested else { return }
        DispatchQueue.main.async { [weak view] in
            guard let view, view.window != nil, workspace.tablet.focus?.id == focus?.id,
                  workspace.session.layout.selected == path else { return }
            workspace.tablet.focus = nil
            view.becomeFirstResponder()
            view.scrollRangeToVisible(view.selectedRange)
            UIAccessibility.post(notification: .layoutChanged, argument: view)
        }
    }
}
