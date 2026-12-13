import Foundation

// One document per path in this window. Narrowing the window changes visibility
// only. The two pane assignments and the full UIKit selections stay intact.
struct TabletLayout: Codable, Equatable {
    private(set) var tabs = [String]()
    private(set) var primary: String?
    private(set) var secondary: String?
    private(set) var selected: String?
    var inspector = false
    var selections = [String: NSRange]()
    var modes = [String: String]()

    func visible(split: Bool) -> [String] {
        (split ? [primary, secondary] : [selected]).compactMap { $0 }
    }

    mutating func open(_ path: String, beside: Bool = false) {
        if !tabs.contains(path) { tabs.append(path) }
        if path != primary, path != secondary {
            if beside, let selected {
                primary = selected
                secondary = path
            } else if secondary != nil && selected == secondary {
                secondary = path
            } else {
                primary = path
            }
        }
        selected = path
    }

    // A copy can finish after focus moved to the other editor or the source tab closed.
    mutating func openCopy(_ copy: String, of source: String) -> Bool {
        guard !tabs.contains(copy), primary == source || secondary == source else { return false }
        tabs.append(copy)
        if primary == source { primary = copy } else { secondary = copy }
        if selected == source { selected = copy }
        selections[copy] = selections[source]
        modes[copy] = modes[source]
        return true
    }

    mutating func cycle(_ step: Int) {
        guard let selected, let index = tabs.firstIndex(of: selected) else { return }
        open(tabs[(index + tabs.count + step) % tabs.count])
    }

    mutating func collapse() {
        primary = selected
        secondary = nil
    }

    mutating func close(_ path: String) {
        guard let index = tabs.firstIndex(of: path) else { return }
        tabs.remove(at: index)
        selections[path] = nil
        modes[path] = nil
        if primary == path {
            primary = secondary ?? (tabs.indices.contains(index) ? tabs[index] : tabs.last)
            secondary = nil
        } else if secondary == path {
            secondary = nil
        }
        if selected == path { selected = primary }
        if tabs.isEmpty { inspector = false }
    }
}

extension Markdown {
    struct Heading: Identifiable {
        let id: Int
        let title: String
        let level: Int
    }

    static func outline(_ text: String) -> [Heading] {
        var headings = [Heading]()
        lines(text) { raw, offset in
            var line = (raw as String)[...]
            if offset == 0, line.first == "\u{feff}" { line = line.dropFirst() }
            let indent = line.prefix { $0 == " " }
            guard indent.count <= 3 else { return }
            line = line.dropFirst(indent.count)
            let depth = line.prefix { $0 == "#" }.count
            guard (1...6).contains(depth), line.dropFirst(depth).first?.isWhitespace == true else { return }
            var title = line.dropFirst(depth).trimmingCharacters(in: .whitespaces)
            let suffix = title.reversed().prefix { $0 == "#" }.count
            if suffix > 0, title.dropLast(suffix).last?.isWhitespace == true {
                title = title.dropLast(suffix).trimmingCharacters(in: .whitespaces)
            }
            if !title.isEmpty { headings.append(Heading(id: offset, title: title, level: depth)) }
        }
        return headings
    }
}
