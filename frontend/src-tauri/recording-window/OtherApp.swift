// What dictation needs from the program in front: where the cursor is, what is selected, and pasting.
// Everything except the name of the program needs the Accessibility permission.
import AppKit
import Carbon.HIToolbox

/// The program in front and the field with the cursor
struct Target: Encodable {
  enum Field: String, Encodable {
    case text, other, secure
    /// Some programs tell nothing about their fields
    case unknown
  }

  var appId: String?
  var appName: String?
  var field = Field.unknown
  var url: String?
  var selectedText: String?
  /// The end of the text before the cursor
  var textBefore: String?

  /// Call it off the main thread: the other program may answer slowly.
  static func current() -> Target {
    var target = Target()
    guard let app = NSWorkspace.shared.frontmostApplication else { return target }
    target.appId = app.bundleIdentifier
    target.appName = app.localizedName
    // Asking Meetily itself would wait for its main thread
    guard AXIsProcessTrusted(), app.processIdentifier != getpid() else { return target }
    // For every element of this process
    AXUIElementSetMessagingTimeout(AXUIElementCreateSystemWide(), 0.25)
    let element = AXUIElementCreateApplication(app.processIdentifier)
    if IsSecureEventInputEnabled() {
      target.field = .secure
      return target
    }
    var found = element.element(kAXFocusedUIElementAttribute)
    if found == nil {
      // Programs made with Electron tell nothing until somebody asks for it
      AXUIElementSetAttributeValue(element, "AXManualAccessibility" as CFString, kCFBooleanTrue)
      usleep(100_000)
      found = element.element(kAXFocusedUIElementAttribute)
    }
    guard let focused = found else { return target }
    target.field = focused.field
    if target.field == .secure { return target }
    target.url = focused.pageAddress ?? element.element(kAXFocusedWindowAttribute)?.string(kAXDocumentAttribute)
    target.selectedText = focused.string(kAXSelectedTextAttribute).flatMap { $0.isEmpty ? nil : $0 }
    target.textBefore = focused.textBefore(40)
    return target
  }
}

extension AXUIElement {
  fileprivate func value(_ name: String) -> CFTypeRef? {
    var value: CFTypeRef?
    return AXUIElementCopyAttributeValue(self, name as CFString, &value) == .success ? value : nil
  }

  fileprivate func string(_ name: String) -> String? {
    let value = value(name)
    return value as? String ?? (value as? URL)?.absoluteString
  }

  fileprivate func element(_ name: String) -> AXUIElement? {
    guard let value = value(name), CFGetTypeID(value) == AXUIElementGetTypeID() else { return nil }
    return (value as! AXUIElement)
  }

  fileprivate var field: Target.Field {
    if string(kAXSubroleAttribute) == kAXSecureTextFieldSubrole { return .secure }
    guard let role = string(kAXRoleAttribute) else { return .unknown }
    if [kAXTextFieldRole, kAXTextAreaRole, kAXComboBoxRole].contains(role) { return .text }
    var isSettable = DarwinBoolean(false)
    AXUIElementIsAttributeSettable(self, kAXSelectedTextRangeAttribute as CFString, &isSettable)
    if isSettable.boolValue { return .text }
    let others = [
      kAXButtonRole, kAXCheckBoxRole, kAXRadioButtonRole, kAXPopUpButtonRole, kAXSliderRole, kAXImageRole, kAXListRole,
      kAXOutlineRole, kAXTableRole, kAXBrowserRole,
      // The page itself, not a field in it
      "AXWebArea",
    ]
    return others.contains(role) ? .other : .unknown
  }

  /// The address of the page around this element, in a browser
  fileprivate var pageAddress: String? {
    var current: AXUIElement? = self
    let end = Date().addingTimeInterval(0.4)
    for _ in 0..<60 {
      guard let element = current, Date() < end else { return nil }
      if element.string(kAXRoleAttribute) == "AXWebArea" { return element.string(kAXURLAttribute) }
      current = element.element(kAXParentAttribute)
    }
    return nil
  }

  fileprivate func textBefore(_ length: Int) -> String? {
    guard let selection = value(kAXSelectedTextRangeAttribute), CFGetTypeID(selection) == AXValueGetTypeID() else { return nil }
    var range = CFRange()
    guard AXValueGetValue(selection as! AXValue, .cfRange, &range), range.location >= 0 else { return nil }
    let start = max(0, range.location - length)
    var before = CFRange(location: start, length: range.location - start)
    if before.length == 0 { return "" }
    guard let parameter = AXValueCreate(.cfRange, &before) else { return nil }
    var text: CFTypeRef?
    let name = kAXStringForRangeParameterizedAttribute as CFString
    guard AXUIElementCopyParameterizedAttributeValue(self, name, parameter, &text) == .success else { return nil }
    return text as? String
  }
}

/// Puts text on the clipboard, and what was there back
final class Clipboard {
  /// Clipboard managers skip what has this type
  static let transient = NSPasteboard.PasteboardType("org.nspasteboard.TransientType")

  private let pasteboard: NSPasteboard
  private let saved: [[NSPasteboard.PasteboardType: Data]]
  private var ownChange = 0
  /// The one whose text is on the clipboard until its old content returns
  private static var waiting: Clipboard?

  init(_ pasteboard: NSPasteboard = .general) {
    self.pasteboard = pasteboard
    if let last = Self.waiting, last.pasteboard == pasteboard, last.ownChange == pasteboard.changeCount {
      // What is there now is the dictation before, not what the user has copied
      saved = last.saved
      return
    }
    saved = (pasteboard.pasteboardItems ?? []).map { item in
      item.types.reduce(into: [:]) { contents, type in contents[type] = item.data(forType: type) }
    }
  }

  func write(_ text: String, isTransient: Bool) {
    let item = NSPasteboardItem()
    item.setString(text, forType: .string)
    if isTransient { item.setString("", forType: Self.transient) }
    pasteboard.clearContents()
    pasteboard.writeObjects([item])
    ownChange = pasteboard.changeCount
    Self.waiting = self
  }

  /// The text stays on the clipboard
  static func forget() { waiting = nil }

  /// Not if something was copied in the meantime
  func restore() {
    if Self.waiting === self { Self.waiting = nil }
    guard pasteboard.changeCount == ownChange else { return }
    pasteboard.clearContents()
    pasteboard.writeObjects(
      saved.map { contents in
        let item = NSPasteboardItem()
        for (type, data) in contents { item.setData(data, forType: type) }
        return item
      })
  }
}

enum Keyboard {
  /// Tells own key events from those of the user
  static let ownMark: Int64 = 0x4D54_4C59

  /// Command and the key that types this letter, whatever the layout. Main thread only.
  static func press(_ letter: String) { press(key: key(for: letter), flags: .maskCommand) }

  static func press(key: CGKeyCode, flags: CGEventFlags = []) {
    // Not the state of the real keyboard: the user may still hold Option
    let source = CGEventSource(stateID: .privateState)
    for isDown in [true, false] {
      let event = CGEvent(keyboardEventSource: source, virtualKey: key, keyDown: isDown)
      event?.flags = flags
      event?.setIntegerValueField(.eventSourceUserData, value: ownMark)
      event?.post(tap: .cghidEventTap)
    }
  }

  static func key(for letter: String) -> CGKeyCode {
    let standard = CGKeyCode(letter == "c" ? kVK_ANSI_C : kVK_ANSI_V)
    guard let source = TISCopyCurrentKeyboardLayoutInputSource()?.takeRetainedValue(),
      let pointer = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData)
    else { return standard }
    let data = Unmanaged<CFData>.fromOpaque(pointer).takeUnretainedValue() as Data
    return data.withUnsafeBytes { bytes in
      guard let layout = bytes.bindMemory(to: UCKeyboardLayout.self).baseAddress else { return standard }
      func types(_ key: CGKeyCode) -> String {
        var dead: UInt32 = 0, count = 0
        var letters = [UniChar](repeating: 0, count: 4)
        // With Command, layouts like the Russian one type Latin letters
        UCKeyTranslate(
          layout, key, UInt16(kUCKeyActionDown), UInt32(cmdKey >> 8), UInt32(LMGetKbdType()),
          OptionBits(kUCKeyTranslateNoDeadKeysMask), &dead, letters.count, &count, &letters)
        return String(utf16CodeUnits: letters, count: count).lowercased()
      }
      if types(standard) == letter { return standard }
      return (0..<CGKeyCode(128)).first { types($0) == letter } ?? standard
    }
  }
}

/// For Rust, which gives it back to `dictation_free`
private func json(_ value: some Encodable) -> UnsafeMutablePointer<CChar>? {
  (try? JSONEncoder().encode(value)).flatMap { strdup(String(decoding: $0, as: UTF8.self)) }
}

@_cdecl("dictation_free")
public func dictationFree(_ text: UnsafeMutablePointer<CChar>?) { free(text) }

/// Whether Meetily may paste. With `ask`, macOS shows its question the first time.
@_cdecl("dictation_is_trusted")
public func dictationIsTrusted(_ ask: Bool) -> Bool {
  AXIsProcessTrustedWithOptions([kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String: ask] as CFDictionary)
}

/// A `Target` as JSON. Not on the main thread.
@_cdecl("dictation_target")
public func dictationTarget() -> UnsafeMutablePointer<CChar>? { json(Target.current()) }

/// Not on the main thread. The text on the clipboard, unless a password manager has marked it as a secret
@_cdecl("dictation_copied_text")
public func dictationCopiedText() -> UnsafeMutablePointer<CChar>? {
  return DispatchQueue.main.sync {
    let secret = NSPasteboard.PasteboardType("org.nspasteboard.ConcealedType")
    let pasteboard = NSPasteboard.general
    guard pasteboard.types?.contains(secret) != true else { return nil }
    return pasteboard.string(forType: .string).flatMap { strdup($0) }
  }
}

/// Whether the user holds Shift now
@_cdecl("dictation_is_shift_down")
public func dictationIsShiftDown() -> Bool { CGEventSource.flagsState(.combinedSessionState).contains(.maskShift) }

/// Only copy
@_cdecl("dictation_copy")
public func dictationCopy(_ text: UnsafePointer<CChar>, _ isTransient: Bool) {
  let text = String(cString: text)
  DispatchQueue.main.async {
    Clipboard().write(text, isTransient: isTransient)
    Clipboard.forget()
  }
}

/// Paste into the program in front. Programs read the clipboard late, so its old content returns after a second.
@_cdecl("dictation_paste")
public func dictationPaste(_ text: UnsafePointer<CChar>, _ keepsClipboard: Bool, _ isTransient: Bool, _ pressesReturn: Bool) {
  let text = String(cString: text)
  DispatchQueue.main.async {
    let clipboard = Clipboard()
    clipboard.write(text, isTransient: isTransient)
    Keyboard.press("v")
    if pressesReturn {
      DispatchQueue.main.asyncAfter(deadline: .now() + 0.2) { Keyboard.press(key: CGKeyCode(kVK_Return)) }
    }
    if keepsClipboard {
      DispatchQueue.main.asyncAfter(deadline: .now() + 1) { clipboard.restore() }
    } else {
      Clipboard.forget()
    }
  }
}
