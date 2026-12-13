import Carbon.HIToolbox

enum Shortcut: Int, CaseIterable {
    case off, menu, inbox, note, capture

    var key: (String, Int)? {
        switch self {
        case .off, .menu: return nil
        case .inbox: return ("I", kVK_ANSI_I)
        case .note: return ("N", kVK_ANSI_N)
        case .capture: return ("C", kVK_ANSI_C)
        }
    }
}

// Register only the chosen key. No keyboard monitor or event tap.
final class HotKey {
    private var handler: EventHandlerRef?
    private var registration: EventHotKeyRef?
    var pressed: () -> Void = {}

    init() {
        var event = EventTypeSpec(eventClass: OSType(kEventClassKeyboard),
                                  eventKind: UInt32(kEventHotKeyPressed))
        InstallEventHandler(GetApplicationEventTarget(), { _, _, context in
            guard let context else { return OSStatus(eventNotHandledErr) }
            Unmanaged<HotKey>.fromOpaque(context).takeUnretainedValue().pressed()
            return noErr
        }, 1, &event, Unmanaged.passUnretained(self).toOpaque(), &handler)
    }

    func replace(with choice: Shortcut) -> Bool {
        var next: EventHotKeyRef?
        if let (_, code) = choice.key {
            let id = EventHotKeyID(signature: 0x52737461, id: UInt32(choice.rawValue))
            guard handler != nil,
                  RegisterEventHotKey(UInt32(code), UInt32(cmdKey | controlKey | optionKey),
                                      id, GetApplicationEventTarget(), UInt32(kEventHotKeyExclusive),
                                      &next) == noErr else { return false }
        }
        if let registration { UnregisterEventHotKey(registration) }
        registration = next
        return true
    }

    deinit {
        if let registration { UnregisterEventHotKey(registration) }
        if let handler { RemoveEventHandler(handler) }
    }
}
