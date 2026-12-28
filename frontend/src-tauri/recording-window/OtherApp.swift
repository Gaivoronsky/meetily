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
  var windowTitle: String?
  /// The end of the text before the cursor
  var textBefore: String?
  /// The cursor is in a terminal, which can be a part of an editor
  var isTerminal = false
  /// The program is for code or for commands, so it may have a terminal somewhere
  var isForCode = false

  /// Call it off the main thread: the other program may answer slowly.
  static func current(textLength: Int) -> Target {
    var target = Target()
    guard let app = NSWorkspace.shared.frontmostApplication else { return target }
    target.appId = app.bundleIdentifier
    target.appName = app.localizedName
    target.isForCode = Self.isForCode(app)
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
    target.textBefore = focused.textBefore(textLength)
    target.windowTitle = element.element(kAXFocusedWindowAttribute)?.string(kAXTitleAttribute)
    let names = [kAXDescriptionAttribute, kAXTitleAttribute, kAXRoleDescriptionAttribute, kAXIdentifierAttribute, "AXDOMIdentifier"]
    let classes = (focused.value("AXDOMClassList") as? [String] ?? []).joined(separator: " ")
    target.isTerminal = (names.compactMap(focused.string) + [classes]).contains { name in
      ["terminal", "терминал", "xterm"].contains { name.lowercased().contains($0) }
    }
    return target
  }

  /// By what the program tells about itself: its category, and that it runs scripts or opens connections to a shell
  private static func isForCode(_ app: NSRunningApplication) -> Bool {
    guard let place = app.bundleURL?.standardizedFileURL, let about = Bundle(url: place)?.infoDictionary else { return true }
    if about["LSApplicationCategoryType"] as? String == "public.app-category.developer-tools" { return true }
    let documents = about["CFBundleDocumentTypes"] as? [[String: Any]] ?? []
    if documents.contains(where: { $0["CFBundleTypeRole"] as? String == "Shell" }) { return true }
    let shells = URL(string: "ssh://localhost").map(NSWorkspace.shared.urlsForApplications(toOpen:)) ?? []
    return shells.contains { $0.standardizedFileURL == place }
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
    write(item, isTransient: isTransient)
  }

  /// As a copied picture, not as a file
  func write(picture: Data, isTransient: Bool) {
    let item = NSPasteboardItem()
    item.setData(picture, forType: .png)
    if let tiff = NSBitmapImageRep(data: picture)?.tiffRepresentation { item.setData(tiff, forType: .tiff) }
    write(item, isTransient: isTransient)
  }

  private func write(_ item: NSPasteboardItem, isTransient: Bool) {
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

  /// The parts of a text that one event can hold, without cutting a character. A line break stands alone.
  static func parts(_ text: String) -> [String] {
    var parts: [String] = []
    for character in text.replacingOccurrences(of: "\r\n", with: "\n") {
      if character != "\n", let last = parts.last, last != "\n", last.utf16.count + character.utf16.count <= 20 {
        parts[parts.count - 1].append(character)
      } else {
        parts.append(String(character))
      }
    }
    return parts
  }

  /// Types a part, whatever the layout is
  static func type(_ part: String) {
    // Return alone would send a message
    if part == "\n" { return press(key: CGKeyCode(kVK_Return), flags: .maskShift) }
    let source = CGEventSource(stateID: .privateState), letters = Array(part.utf16)
    for isDown in [true, false] {
      let event = CGEvent(keyboardEventSource: source, virtualKey: 0, keyDown: isDown)
      event?.keyboardSetUnicodeString(stringLength: letters.count, unicodeString: letters)
      event?.flags = []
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

/// A `Target` as JSON, with so many letters before the cursor. Not on the main thread.
@_cdecl("dictation_target")
public func dictationTarget(_ textLength: Int32) -> UnsafeMutablePointer<CChar>? { json(Target.current(textLength: Int(textLength))) }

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

@_cdecl("dictation_are_modifiers_down")
public func dictationAreModifiersDown() -> Bool {
  !CGEventSource.flagsState(.combinedSessionState).isDisjoint(with: [.maskCommand, .maskAlternate, .maskControl, .maskShift])
}

/// Only copy
@_cdecl("dictation_copy")
public func dictationCopy(_ text: UnsafePointer<CChar>, _ isTransient: Bool) {
  let text = String(cString: text)
  DispatchQueue.main.async {
    Clipboard().write(text, isTransient: isTransient)
    Clipboard.forget()
  }
}

/// What goes into the program in front, piece after piece. If the user goes to another program meanwhile, nothing
/// more is written there: the rest of the text stays on the clipboard.
final class Insertion {
  struct Step {
    /// What is left if the insertion ends before this
    let rest: String
    /// Until the next one
    let pause: Double
    let run: () -> Void
  }

  private let program = NSWorkspace.shared.frontmostApplication?.processIdentifier
  private let done: (Bool) -> Void
  private let isTransient: Bool

  init(isTransient: Bool, done: @escaping (Bool) -> Void) {
    self.isTransient = isTransient
    self.done = done
  }

  func run(_ steps: ArraySlice<Step>) {
    guard let step = steps.first else { return done(true) }
    guard NSWorkspace.shared.frontmostApplication?.processIdentifier == program else {
      if !step.rest.isEmpty {
        Clipboard().write(step.rest, isTransient: isTransient)
        Clipboard.forget()
      }
      return done(false)
    }
    step.run()
    DispatchQueue.main.asyncAfter(deadline: .now() + step.pause) { self.run(steps.dropFirst()) }
  }

  static func pressReturn() -> Step { Step(rest: "", pause: 0.05) { Keyboard.press(key: CGKeyCode(kVK_Return)) } }
}

/// Whether everything was written. Called once for each insertion, on the main thread.
public typealias OnDone = @convention(c) (Bool) -> Void

private struct Pasted: Decodable {
  let text: String?
  /// Path of a PNG
  let picture: String?
}

/// Paste texts and pictures, one after another. The parts are JSON: [{"text": "..."}, {"picture": "/path.png"}]
@_cdecl("dictation_paste")
public func dictationPaste(
  _ json: UnsafePointer<CChar>, _ keepsClipboard: Bool, _ isTransient: Bool, _ pressesReturn: Bool, _ onDone: @escaping OnDone
) {
  let parts = (try? JSONDecoder().decode([Pasted].self, from: Data(bytes: json, count: strlen(json)))) ?? []
  DispatchQueue.main.async {
    let clipboard = Clipboard()
    var steps = parts.enumerated().map { index, part in
      Insertion.Step(
        rest: parts[index...].compactMap(\.text).joined(separator: "\n\n"),
        // Programs read the clipboard late, and a picture takes them longer
        pause: parts.count > 1 ? 0.45 : pressesReturn ? 0.2 : 0.3
      ) {
        if let text = part.text {
          clipboard.write(text, isTransient: isTransient)
        } else if let path = part.picture, let picture = FileManager.default.contents(atPath: path) {
          clipboard.write(picture: picture, isTransient: isTransient)
        } else {
          return
        }
        Keyboard.press("v")
      }
    }
    if pressesReturn { steps.append(Insertion.pressReturn()) }
    Insertion(isTransient: isTransient) { isWhole in
      if isWhole {
        if keepsClipboard { DispatchQueue.main.asyncAfter(deadline: .now() + 0.7) { clipboard.restore() } } else { Clipboard.forget() }
      }
      onDone(isWhole)
    }.run(steps[...])
  }
}

/// Type into the program in front. The clipboard is not used.
@_cdecl("dictation_type")
public func dictationType(_ text: UnsafePointer<CChar>, _ isTransient: Bool, _ pressesReturn: Bool, _ onDone: @escaping OnDone) {
  let text = String(cString: text)
  DispatchQueue.main.async {
    let parts = Keyboard.parts(text)
    // Programs lose letters if all come at once
    var steps = parts.enumerated().map { index, part in
      Insertion.Step(rest: parts[index...].joined(), pause: 0.008) { Keyboard.type(part) }
    }
    if pressesReturn { steps.append(Insertion.pressReturn()) }
    Insertion(isTransient: isTransient) { onDone($0) }.run(steps[...])
  }
}
