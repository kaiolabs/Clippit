import Carbon
import ClippitIPC
import Foundation

public enum HistoryShortcut: String, CaseIterable, Identifiable, Sendable {
    case controlOptionC, optionSpace, commandShiftV, disabled
    public var id: String { rawValue }
    public var label: String {
        switch self {
        case .controlOptionC: "⌃⌥C"
        case .optionSpace: "⌥Espaço"
        case .commandShiftV: "⌘⇧V"
        case .disabled: "Sem atalho"
        }
    }
    var key: UInt32 {
        switch self {
        case .controlOptionC: UInt32(kVK_ANSI_C)
        case .optionSpace: UInt32(kVK_Space)
        case .commandShiftV: UInt32(kVK_ANSI_V)
        case .disabled: 0
        }
    }
    var modifiers: UInt32 {
        switch self {
        case .controlOptionC: UInt32(controlKey | optionKey)
        case .optionSpace: UInt32(optionKey)
        case .commandShiftV: UInt32(cmdKey | shiftKey)
        case .disabled: 0
        }
    }
}

@MainActor
public final class GlobalHotKey {
    private var key: EventHotKeyRef?
    private var handler: EventHandlerRef?
    private let action: @MainActor () -> Void
    private static let signature: OSType = 0x434C4950

    public init(action: @escaping @MainActor () -> Void) throws {
        self.action = action
        var event = EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed))
        let context = Unmanaged.passUnretained(self).toOpaque()
        let status = InstallEventHandler(GetApplicationEventTarget(), { _, event, context in
            guard let event, let context else { return OSStatus(eventNotHandledErr) }
            var id = EventHotKeyID()
            guard GetEventParameter(event, EventParamName(kEventParamDirectObject), EventParamType(typeEventHotKeyID),
                                    nil, MemoryLayout<EventHotKeyID>.size, nil, &id) == noErr,
                  id.signature == 0x434C4950, id.id == 1
            else { return OSStatus(eventNotHandledErr) }
            let owner = Unmanaged<GlobalHotKey>.fromOpaque(context).takeUnretainedValue()
            Task { @MainActor in owner.action() }
            return noErr
        }, 1, &event, context, &handler)
        guard status == noErr else { throw IPCError.system(status) }
    }

    public func register(_ shortcut: HistoryShortcut) throws {
        var replacement: EventHotKeyRef?
        if shortcut != .disabled {
            let id = EventHotKeyID(signature: Self.signature, id: 1)
            let status = RegisterEventHotKey(shortcut.key, shortcut.modifiers, id, GetApplicationEventTarget(), 0, &replacement)
            guard status == noErr else { throw IPCError.system(status) }
        }
        if let key { UnregisterEventHotKey(key) }
        key = replacement
    }

    public func stop() {
        if let key { UnregisterEventHotKey(key) }
        if let handler { RemoveEventHandler(handler) }
        key = nil
        handler = nil
    }
}
