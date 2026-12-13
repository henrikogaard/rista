import Foundation

struct ReadingOptions: Codable, Equatable {
    var appearance: String?
    var size: Int?

    func overriding(_ base: ReadingOptions) -> ReadingOptions {
        ReadingOptions(appearance: appearance ?? base.appearance, size: size ?? base.size)
    }
}

struct Preferences: Codable, Identifiable {
    var id = UUID()
    var app = ReadingOptions()
    var vaults = [UUID: ReadingOptions]()
    private struct Snapshot: Codable {
        let app: ReadingOptions
        let vaults: [UUID: ReadingOptions]
    }
    private var previous: Snapshot?
    var canRestore: Bool { previous != nil }

    func effective(_ id: UUID?) -> ReadingOptions {
        guard let id, let options = vaults[id] else { return app }
        return options.overriding(app)
    }

    mutating func apply(_ preview: PreferencesImport, to target: UUID?) {
        let before = Snapshot(app: app, vaults: vaults)
        app = preview.app.overriding(app)
        if let target, preview.vault != ReadingOptions() {
            vaults[target] = preview.vault.overriding(vaults[target] ?? ReadingOptions())
        }
        if app != before.app || vaults != before.vaults { previous = before }
    }

    mutating func restore() {
        guard let previous else { return }
        app = previous.app
        vaults = previous.vaults
        self.previous = nil
    }

    func export(vault id: UUID?) throws -> Data {
        func fields(_ options: ReadingOptions) -> [String: Any] {
            var values = [String: Any]()
            values["appearance"] = options.appearance
            values["editor_font_size"] = options.size
            return values
        }
        var json: [String: Any] = ["format": "rista-preferences", "version": 1,
                                   "platform": "ios", "app": fields(app)]
        if let id, let vault = vaults[id] { json["vault"] = fields(vault) }
        return try JSONSerialization.data(withJSONObject: json, options: [.prettyPrinted, .sortedKeys])
    }
}

struct PreferencesImport: Identifiable {
    let id = UUID()
    let app: ReadingOptions
    let vault: ReadingOptions
    let skipped: [String]

    init(_ data: Data) throws {
        func integer(_ value: Any?) -> Int? {
            guard let number = value as? NSNumber, CFGetTypeID(number) != CFBooleanGetTypeID()
            else { return nil }
            return Int(exactly: number)
        }
        guard data.count <= 2 << 20, let json = try JSONSerialization.jsonObject(with: data) as? [String: Any],
              json["format"] as? String == "rista-preferences", integer(json["version"]) == 1
        else { throw CocoaError(.fileReadCorruptFile) }
        let sections = json.filter { !["format", "version", "platform"].contains($0.key) }
        let count = sections.values.reduce(0) { $0 + max(1, ($1 as? [String: Any])?.count ?? 1) }
        guard count <= 512 else { throw CocoaError(.fileReadTooLarge) }

        var ignored = json.keys.filter { !["format", "version", "platform", "app", "vault"].contains($0) }
        func parse(_ name: String) -> ReadingOptions {
            var options = ReadingOptions()
            guard let values = json[name] as? [String: Any] else {
                if json[name] != nil { ignored.append(name) }
                return options
            }
            for (key, value) in values {
                if key == "appearance", let mode = value as? String, ["dark", "light", "system"].contains(mode) {
                    options.appearance = mode
                } else if key == "editor_font_size", let size = integer(value), (10...28).contains(size) {
                    options.size = size
                } else { ignored.append(name + "." + key) }
            }
            return options
        }
        app = parse("app")
        vault = parse("vault")
        skipped = ignored.sorted()
    }
}
