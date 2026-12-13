import Foundation

enum Markdown {
    static func isNote(_ path: String) -> Bool {
        ["md", "markdown"].contains((path as NSString).pathExtension.lowercased())
    }

    struct Checkbox: Identifiable {
        let id: Int // UTF-16 offset of just the marker, even with CRLF, BOM and emoji
        let done: Bool
        let title: String

        func toggling(in source: String) -> String {
            (source as NSString).replacingCharacters(in: NSRange(location: id, length: 1), with: done ? " " : "x")
        }
    }

    private static let listMarker = try! NSRegularExpression(pattern: #"^(?:[-+*]|[0-9]{1,9}[.)])(?=[ \t]|$)"#)
    private static let taskPattern = try! NSRegularExpression(pattern: #"^\s*(?:[-+*]|\d+[.)])\s+\[([ xX])\]\s+(.*)$"#)
    private static let linkPattern = try! NSRegularExpression(
        pattern: #"\[\[([^\]|]+)(?:\|[^\]]*)?\]\]|\[[^\]]*\](?:\((?:<([^>]+)>|([^\s)]+))(?:\s+"[^"]*")?\)|\[([^\]]+)\])"#)

    private static func lines(_ source: String, visit: (NSString, Int) -> Void) {
        let text = source as NSString
        var yaml = false
        var fence: String?
        var listColumns = [Int]()
        var start = 0
        while start < text.length {
            var next = 0, end = 0
            text.getLineStart(nil, end: &next, contentsEnd: &end, for: NSRange(location: start, length: 0))
            // Ignore only the file's BOM for parsing. Callers edit the original UTF-16 offsets.
            let offset = start == 0 && text.character(at: 0) == 0xfeff ? 1 : start
            let line = text.substring(with: NSRange(location: offset, length: end - offset))
            defer { start = next }
            let stripped = line.trimmingCharacters(in: .whitespaces)
            if stripped.isEmpty { continue }
            let indent = contentColumn(line[...])
            if start == 0 && indent < 4 && stripped == "---" { yaml = true; continue }
            if yaml {
                if indent < 4 && (stripped == "---" || stripped == "...") { yaml = false }
                continue
            }
            if let marker = fence {
                let base = listColumns.last ?? 0
                if indent >= base {
                    if indent < base + 4 && stripped.hasPrefix(marker) && stripped.allSatisfy({ $0 == marker.first }) {
                        fence = nil
                    }
                    continue
                }
                fence = nil // Leaving a list item ends its fenced block.
            }
            // Code starts four columns beyond the containing list item's content.
            while let parent = listColumns.last, indent < parent { listColumns.removeLast() }
            if indent >= (listColumns.last ?? 0) + 4 { continue }
            if stripped.hasPrefix("```") || stripped.hasPrefix("~~~") {
                fence = String(stripped.prefix { $0 == stripped.first })
                continue
            }
            if let marker = listMarker.firstMatch(in: stripped, range: NSRange(location: 0, length: stripped.utf16.count)) {
                let end = indent + marker.range.length
                let column = contentColumn(stripped.dropFirst(marker.range.length), from: end)
                listColumns.append((1...4).contains(column - end) ? column : end + 1)
                if column > end + 4 { continue }
            }
            visit(line as NSString, offset)
        }
    }

    private static func contentColumn(_ line: Substring, from start: Int = 0) -> Int {
        line.prefix { $0 == " " || $0 == "\t" }.reduce(start) { column, character in
            column + (character == "\t" ? 4 - column % 4 : 1)
        }
    }

    static func tasks(_ text: String) -> [Checkbox] {
        var result = [Checkbox]()
        lines(text) { line, start in
            guard let match = taskPattern.firstMatch(in: line as String, range: NSRange(location: 0, length: line.length))
            else { return }
            let marker = match.range(at: 1)
            result.append(Checkbox(id: start + marker.location, done: line.substring(with: marker) != " ",
                                   title: line.substring(with: match.range(at: 2))))
        }
        return result
    }

    struct Link: Hashable {
        let path: String
        let wiki: Bool

        func resolve(from source: String, paths: [String]) -> String? {
            let raw = String(path.prefix { $0 != "#" && $0 != "?" })
            let value = wiki ? raw : (raw.removingPercentEncoding ?? raw)
            if value.isEmpty { return source }
            guard !value.contains(":"), !value.hasPrefix("//") else { return nil }
            let relative = value.hasPrefix("../") || value.hasPrefix("./")
            var stack = (wiki && !relative || value.hasPrefix("/")) ? [] : source.split(separator: "/").dropLast().map(String.init)
            for part in value.split(separator: "/") {
                if part == ".." {
                    guard stack.popLast() != nil else { return nil }
                } else if part != "." { stack.append(String(part)) }
            }
            let name = stack.joined(separator: "/")
            func matches(_ item: String) -> Bool {
                item == name || item == name + ".md" || item == name + ".markdown"
            }
            let candidates = paths.filter { matches($0) || (wiki && !value.contains("/") && matches(($0 as NSString).lastPathComponent)) }
            return candidates.count == 1 ? candidates.first : nil
        }
    }

    static func links(_ text: String) -> [Link] {
        var references = [String: String]()
        var found = [(String, Int)]()
        lines(text) { line, _ in
            let string = line as String
            if string.hasPrefix("["), let split = string.range(of: "]:") {
                let key = string[..<split.lowerBound].dropFirst().lowercased()
                references[key] = string[split.upperBound...].trimmingCharacters(in: .whitespaces)
                return
            }
            for match in linkPattern.matches(in: string, range: NSRange(location: 0, length: line.length)) {
                for i in 1...4 where match.range(at: i).location != NSNotFound {
                    found.append((line.substring(with: match.range(at: i)), i))
                }
            }
        }
        var seen = Set<Link>()
        return found.compactMap { value, group in
            guard let target = group == 4 ? references[value.lowercased()] : value else { return nil }
            let link = Link(path: target, wiki: group == 1)
            return seen.insert(link).inserted ? link : nil
        }
    }

    static func attachmentLink(_ path: String, from source: String) -> String {
        let name = (path as NSString).lastPathComponent
        let label = name.replacingOccurrences(of: "[", with: "\\[").replacingOccurrences(of: "]", with: "\\]")
        let allowed = CharacterSet.alphanumerics.union(CharacterSet(charactersIn: "/-._~"))
        let relative = String(repeating: "../", count: source.split(separator: "/").dropLast().count) + path
        let image = ["jpg", "jpeg", "png", "gif", "heic", "webp"].contains((name as NSString).pathExtension.lowercased())
        return (image ? "!" : "") + "[\(label)](\(relative.addingPercentEncoding(withAllowedCharacters: allowed) ?? relative))"
    }
}
