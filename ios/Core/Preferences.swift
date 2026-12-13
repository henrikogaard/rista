import Foundation

struct ReadingOptions: Codable {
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

    func effective(_ id: UUID?) -> ReadingOptions {
        guard let id, let options = vaults[id] else { return app }
        return options.overriding(app)
    }

    mutating func apply(_ preview: PreferencesImport, to target: UUID?) {
        app = preview.app.overriding(app)
        if let target {
            vaults[target] = preview.vault.overriding(vaults[target] ?? ReadingOptions())
        }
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
        guard let json = try JSONSerialization.jsonObject(with: data) as? [String: Any],
              json["format"] as? String == "rista-preferences", integer(json["version"]) == 1
        else { throw CocoaError(.fileReadCorruptFile) }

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
