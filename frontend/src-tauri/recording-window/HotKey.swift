import AppKit
import Carbon.HIToolbox

/// A combination like "alt+shift+KeyR": modifiers, then the `code` of a KeyboardEvent, which names the
/// place of a key and not its letter.
struct Shortcut: Equatable {
  let key: UInt32
  let modifiers: UInt32
  /// What the keys are called on the keyboard
  let caps: [String]

  struct Combination: Equatable {
    let key: UInt32
    let modifiers: UInt32
  }

  init?(_ text: String) {
    var parts = text.split(separator: "+").map(String.init)
    guard let code = parts.popLast(), let key = Self.keys[code] else { return nil }
    var modifiers = 0, caps: [String] = []
    // In the order of the menus of macOS
    for (name, mask, cap) in [("ctrl", controlKey, "⌃"), ("alt", optionKey, "⌥"), ("shift", shiftKey, "⇧"), ("cmd", cmdKey, "⌘")]
    where parts.contains(name) {
      modifiers |= mask
      caps.append(cap)
    }
    self.key = UInt32(key)
    self.modifiers = UInt32(modifiers)
    self.caps = caps + [Self.cap(code)]
  }

  /// What the keys of a stored shortcut are called. Also those that only dictation knows, see LoneKey.
  static func caps(_ text: String?) -> [String] {
    guard let text else { return [] }
    let isTwice = text.hasSuffix("*2")
    if let name = lone[isTwice ? String(text.dropLast(2)) : text] { return [isTwice ? "\(name) ×2" : name] }
    return Shortcut(text)?.caps ?? []
  }

  private static let lone = [
    "MetaRight": "right ⌘", "AltRight": "right ⌥", "ControlRight": "right ⌃", "ShiftRight": "right ⇧", "Fn": "fn",
    "MetaLeft": "left ⌘", "AltLeft": "left ⌥", "ControlLeft": "left ⌃",
    "Mouse3": "middle button", "Mouse4": "button 4", "Mouse5": "button 5",
  ]

  static func cap(_ code: String) -> String {
    if let name = names[code] { return name }
    for prefix in ["Key", "Digit"] where code.hasPrefix(prefix) { return String(code.dropFirst(prefix.count)) }
    return code
  }

  private static let names = [
    "Escape": "esc", "Enter": "↩", "NumpadEnter": "⌤", "Backspace": "⌫", "Delete": "⌦", "Tab": "⇥", "ArrowLeft": "←", "ArrowRight": "→",
    "ArrowUp": "↑", "ArrowDown": "↓", "Home": "↖", "End": "↘", "PageUp": "⇞", "PageDown": "⇟", "Minus": "-", "Equal": "=",
    "BracketLeft": "[", "BracketRight": "]", "Backslash": "\\", "Semicolon": ";", "Quote": "'", "Backquote": "`",
    "Comma": ",", "Period": ".", "Slash": "/", "IntlBackslash": "§",
  ]

  private static let keys: [String: Int] = {
    var keys = [
      "Escape": kVK_Escape, "Space": kVK_Space, "Enter": kVK_Return, "Backspace": kVK_Delete, "Delete": kVK_ForwardDelete, "Tab": kVK_Tab,
      "ArrowLeft": kVK_LeftArrow, "ArrowRight": kVK_RightArrow, "ArrowUp": kVK_UpArrow, "ArrowDown": kVK_DownArrow,
      "Home": kVK_Home, "End": kVK_End, "PageUp": kVK_PageUp, "PageDown": kVK_PageDown, "Minus": kVK_ANSI_Minus,
      "Equal": kVK_ANSI_Equal, "BracketLeft": kVK_ANSI_LeftBracket, "BracketRight": kVK_ANSI_RightBracket,
      "Backslash": kVK_ANSI_Backslash, "Semicolon": kVK_ANSI_Semicolon, "Quote": kVK_ANSI_Quote, "Backquote": kVK_ANSI_Grave,
      "Comma": kVK_ANSI_Comma, "Period": kVK_ANSI_Period, "Slash": kVK_ANSI_Slash, "IntlBackslash": kVK_ISO_Section,
      "NumpadEnter": kVK_ANSI_KeypadEnter, "NumpadAdd": kVK_ANSI_KeypadPlus, "NumpadSubtract": kVK_ANSI_KeypadMinus,
      "NumpadMultiply": kVK_ANSI_KeypadMultiply, "NumpadDivide": kVK_ANSI_KeypadDivide, "NumpadDecimal": kVK_ANSI_KeypadDecimal,
    ]
    let letters = [
      kVK_ANSI_A, kVK_ANSI_B, kVK_ANSI_C, kVK_ANSI_D, kVK_ANSI_E, kVK_ANSI_F, kVK_ANSI_G, kVK_ANSI_H, kVK_ANSI_I, kVK_ANSI_J,
      kVK_ANSI_K, kVK_ANSI_L, kVK_ANSI_M, kVK_ANSI_N, kVK_ANSI_O, kVK_ANSI_P, kVK_ANSI_Q, kVK_ANSI_R, kVK_ANSI_S, kVK_ANSI_T,
      kVK_ANSI_U, kVK_ANSI_V, kVK_ANSI_W, kVK_ANSI_X, kVK_ANSI_Y, kVK_ANSI_Z,
    ]
    for (letter, key) in zip("ABCDEFGHIJKLMNOPQRSTUVWXYZ", letters) { keys["Key\(letter)"] = key }
    let digits = [
      kVK_ANSI_0, kVK_ANSI_1, kVK_ANSI_2, kVK_ANSI_3, kVK_ANSI_4, kVK_ANSI_5, kVK_ANSI_6, kVK_ANSI_7, kVK_ANSI_8, kVK_ANSI_9,
    ]
    let pad = [
      kVK_ANSI_Keypad0, kVK_ANSI_Keypad1, kVK_ANSI_Keypad2, kVK_ANSI_Keypad3, kVK_ANSI_Keypad4, kVK_ANSI_Keypad5,
      kVK_ANSI_Keypad6, kVK_ANSI_Keypad7, kVK_ANSI_Keypad8, kVK_ANSI_Keypad9,
    ]
    for (digit, key) in digits.enumerated() { keys["Digit\(digit)"] = key }
    for (digit, key) in pad.enumerated() { keys["Numpad\(digit)"] = key }
    let functions = [
      kVK_F1, kVK_F2, kVK_F3, kVK_F4, kVK_F5, kVK_F6, kVK_F7, kVK_F8, kVK_F9, kVK_F10, kVK_F11, kVK_F12, kVK_F13, kVK_F14,
      kVK_F15, kVK_F16, kVK_F17, kVK_F18, kVK_F19, kVK_F20,
    ]
    for (index, key) in functions.enumerated() { keys["F\(index + 1)"] = key }
    return keys
  }()
}

/// A key that works in every program while this object lives. It needs no permission.
final class HotKey {
  private static var actions: [UInt32: () -> Void] = [:]
  private static var releases: [UInt32: () -> Void] = [:]
  private static var nextId: UInt32 = 1
  private static let signature = OSType(0x4D54_4C59)  // MTLY
  private static let handler: Void = {
    var kinds = [kEventHotKeyPressed, kEventHotKeyReleased].map {
      EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32($0))
    }
    InstallEventHandler(
      GetApplicationEventTarget(),
      { _, event, _ in
        var id = EventHotKeyID()
        let size = MemoryLayout<EventHotKeyID>.size
        GetEventParameter(event, EventParamName(kEventParamDirectObject), EventParamType(typeEventHotKeyID), nil, size, nil, &id)
        let isPressed = GetEventKind(event) == UInt32(kEventHotKeyPressed)
        guard id.signature == HotKey.signature, let action = (isPressed ? HotKey.actions : HotKey.releases)[id.id] else {
          return OSStatus(eventNotHandledErr)
        }
        action()
        return noErr
      }, kinds.count, &kinds, nil, nil)
  }()

  private static let living = NSHashTable<HotKey>.weakObjects()

  /// Presses of Tandem itself must not come back as one of its shortcuts. Main thread only.
  static func ignoring(key: UInt32, modifiers: UInt32, _ press: () -> Void) {
    let same = living.allObjects.filter { $0.key == key && $0.modifiers == modifiers && $0.reference != nil }
    same.forEach { $0.pause() }
    press()
    if same.isEmpty { return }
    let weak = same.map { hotKey in { [weak hotKey] in _ = hotKey?.resume() } }
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.2) { weak.forEach { $0() } }
  }

  /// Whether this press is one of the shortcuts, so that the program in front does not get it
  static func has(_ event: NSEvent) -> Bool {
    let flags: [(NSEvent.ModifierFlags, Int)] = [(.command, cmdKey), (.option, optionKey), (.control, controlKey), (.shift, shiftKey)]
    let modifiers = flags.reduce(0) { event.modifierFlags.contains($1.0) ? $0 | $1.1 : $0 }
    return living.allObjects.contains { $0.key == UInt32(event.keyCode) && $0.modifiers == UInt32(modifiers) }
  }

  /// The shortcuts that macOS itself uses now, such as those of Spotlight and of screenshots. Tandem never hears them.
  /// Main thread only.
  static func usedByMac() -> [Shortcut.Combination] {
    var all: Unmanaged<CFArray>?
    guard CopySymbolicHotKeys(&all) == noErr, let list = all?.takeRetainedValue() as? [[String: Any]] else { return [] }
    return list.compactMap {
      guard $0[kHISymbolicHotKeyEnabled] as? Bool == true, let key = $0[kHISymbolicHotKeyCode] as? Int,
        let modifiers = $0[kHISymbolicHotKeyModifiers] as? Int
      else { return nil }
      // F12 alone is always in this list, also if nothing uses it
      if key == kVK_F12 && modifiers == 0 { return nil }
      return Shortcut.Combination(key: UInt32(truncatingIfNeeded: key), modifiers: UInt32(truncatingIfNeeded: modifiers))
    }
  }

  /// Whether macOS gives this combination to Tandem, or has given it already. Main thread only.
  static func isPossible(_ shortcut: Shortcut) -> Bool {
    let isLiving = living.allObjects.contains { $0.key == shortcut.key && $0.modifiers == shortcut.modifiers }
    return isLiving || HotKey(key: shortcut.key, modifiers: shortcut.modifiers, action: {}) != nil
  }

  private let id: UInt32
  private let key: UInt32
  private let modifiers: UInt32
  private var reference: EventHotKeyRef?

  /// Nil if macOS refuses the combination
  init?(key: UInt32, modifiers: UInt32 = 0, released: (() -> Void)? = nil, action: @escaping () -> Void) {
    _ = Self.handler
    id = Self.nextId
    (self.key, self.modifiers) = (key, modifiers)
    Self.nextId += 1
    guard resume() else { return nil }
    Self.actions[id] = action
    Self.releases[id] = released
    Self.living.add(self)
  }

  private func resume() -> Bool {
    if reference != nil { return true }
    let own = EventHotKeyID(signature: Self.signature, id: id)
    return RegisterEventHotKey(key, modifiers, own, GetApplicationEventTarget(), 0, &reference) == noErr
  }

  private func pause() {
    if let reference { UnregisterEventHotKey(reference) }
    reference = nil
  }

  deinit {
    pause()
    Self.actions[id] = nil
    Self.releases[id] = nil
  }
}
