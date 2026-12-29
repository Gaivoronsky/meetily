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

  var pid: Int32 = 0
  var appId: String?
  var appName: String?
  var field = Field.unknown
  var url: String?
  var selectedText: String?
  var windowTitle: String?
  /// The end of the text before the cursor
  var textBefore: String?
  /// The start of the text after it. Like `around` only for modes that ask for it.
  var textAfter: String?
  /// Other texts of the window
  var around: [Piece] = []
  /// A line break would send what is there, or go to the next field
  var isSingleLine = false
  /// The text there cannot be changed. Terminals say this too.
  var isReadOnly = false
  /// The cursor is in a terminal, which can be a part of an editor
  var isTerminal = false
  /// The program is for code or for commands, so it may have a terminal somewhere
  var isForCode = false
  /// The program opens web pages
  var isBrowser = false
  /// The field is in a page with an address. Otherwise `url` is only what the window shows, such as the page behind a
  /// panel of the browser.
  var isInPage = false
  /// Addresses of the pages inside of that page that hold the field, such as a chat from somewhere else or of an extension
  var frames: [String] = []
  /// What the program says about itself, such as "public.app-category.healthcare-fitness"
  var category: String?

  /// Call it off the main thread: the other program may answer slowly.
  static func current(textLength: Int, looksAround: Bool) -> Target {
    var target = Target()
    let isTrusted = AXIsProcessTrusted()
    guard let pid = Focus.program(), let app = NSRunningApplication(processIdentifier: pid) else { return target }
    (target.pid, target.appId, target.appName) = (pid, app.bundleIdentifier, app.localizedName)
    target.isForCode = Self.isForCode(app)
    target.isBrowser = Self.opens("https://localhost", app.bundleURL?.standardizedFileURL)
    target.category = app.bundleURL.flatMap(Bundle.init(url:))?.infoDictionary?["LSApplicationCategoryType"] as? String
    // Asking Meetily itself would wait for its main thread
    guard isTrusted, pid != getpid() else { return target }
    let element = AXUIElementCreateApplication(pid)
    let focused = Focus.element(of: element, app)
    target.field = focused?.field ?? .unknown
    // Somebody hides the keyboard, as for a password. macOS does not tell who: a terminal can do it all the time, and
    // some programs forget to end it. So a known field still gets the text, but nothing is read from it.
    let isHidden = IsSecureEventInputEnabled()
    if target.field == .unknown && isHidden { target.field = .secure }
    guard let focused, target.field != .secure else { return target }
    let role = focused.string(kAXRoleAttribute)
    target.isSingleLine = role == kAXTextFieldRole || role == kAXComboBoxRole
    target.isReadOnly = target.field == .text && !focused.isSettable(kAXValueAttribute)
    let page = focused.page
    (target.isInPage, target.frames) = (page?.isWhole == true, page?.frames ?? [])
    target.url = page?.address ?? element.element(kAXFocusedWindowAttribute)?.string(kAXDocumentAttribute)
    if !isHidden {
      target.selectedText = focused.string(kAXSelectedTextAttribute).flatMap { $0.isEmpty ? nil : $0 }
      target.textBefore = focused.textBefore(textLength)
      if looksAround {
        target.textAfter = focused.textAfter(500)
        // Around the page of a browser are other pages, so nothing is read if only the window knows its address. A mail
        // program has the recipient around the page of the mail.
        let isSite = target.url?.lowercased().hasPrefix("http") == true
        if !isSite || page != nil { target.around = Surroundings.pieces(around: focused, in: isSite ? page?.area : nil) }
      }
    }
    target.windowTitle = element.element(kAXFocusedWindowAttribute)?.string(kAXTitleAttribute)
    // Ghostty, which other programs have inside, says it only in its help: accessibilityHelp in
    // https://github.com/ghostty-org/ghostty/blob/main/macos/Sources/Ghostty/Surface%20View/SurfaceView_AppKit.swift
    let names = [kAXDescriptionAttribute, kAXTitleAttribute, kAXRoleDescriptionAttribute, kAXHelpAttribute, kAXIdentifierAttribute, "AXDOMIdentifier"]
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
    return opens("ssh://localhost", place)
  }

  private static func opens(_ address: String, _ place: URL?) -> Bool {
    let programs = URL(string: address).map(NSWorkspace.shared.urlsForApplications(toOpen:)) ?? []
    return programs.contains { $0.standardizedFileURL == place }
  }
}

/// What gets the keys of the user
enum Focus {
  /// A panel, such as that of Spotlight, can have the keyboard while the program behind it stays in front.
  static func program() -> pid_t? {
    let system = AXUIElementCreateSystemWide()
    // For every element of this process
    AXUIElementSetMessagingTimeout(system, 0.25)
    var pid: pid_t = 0
    if let app = system.element(kAXFocusedApplicationAttribute), AXUIElementGetPid(app, &pid) == .success, pid > 0 { return pid }
    return NSWorkspace.shared.frontmostApplication?.processIdentifier
  }

  /// They would show themselves as for a blind user from then on
  private static let sleepers = ["com.microsoft.vscode", "com.vscodium", "com.visualstudio.code", "com.todesktop", "com.exafunction"]
  /// Once is enough: later they answer at once, or have nothing to tell
  private static var asked: Set<pid_t> = []
  private static let lock = NSLock()

  fileprivate static func element(of app: AXUIElement, _ program: NSRunningApplication) -> AXUIElement? {
    if let found = app.element(kAXFocusedUIElementAttribute) { return found }
    let id = program.bundleIdentifier?.lowercased() ?? ""
    lock.lock()
    let isNew = asked.insert(program.processIdentifier).inserted
    lock.unlock()
    if !isNew || sleepers.contains(where: id.hasPrefix) { return nil }
    // Browsers made from Chromium tell about their pages as soon as somebody asks what they are,
    _ = app.string(kAXRoleAttribute)
    var found: AXUIElement?
    let start = Date()
    while Date().timeIntervalSince(start) < 0.5 {
      usleep(30_000)
      found = app.element(kAXFocusedUIElementAttribute)
      // The page comes first, and a moment later the field in it
      guard let found, let role = found.string(kAXRoleAttribute) else { continue }
      if role != "AXWebArea" || found.isSettable(kAXValueAttribute) { return found }
    }
    // Nobody knows yet whether there is a field in it
    if found != nil { return nil }
    // and programs made with Electron some seconds after this
    AXUIElementSetAttributeValue(app, "AXManualAccessibility" as CFString, kCFBooleanTrue)
    return nil
  }

  /// The field with the cursor, and what an insertion there would change
  struct Place: Equatable {
    let field: AXUIElement
    let letters: Int
    let start: Int
    let selected: Int
  }

  /// Nil if the program does not tell all of it at once, or not that its page is loaded. Not on the main thread.
  static func place(in program: pid_t) -> Place? {
    let app = AXUIElementCreateApplication(program)
    AXUIElementSetMessagingTimeout(app, 0.3)
    guard let field = app.element(kAXFocusedUIElementAttribute) else { return nil }
    AXUIElementSetMessagingTimeout(field, 0.3)
    guard field.field == .text, let selection = field.selection, let letters = field.value(kAXNumberOfCharactersAttribute) as? Int,
      let progress = field.page?.area.value("AXLoadingProgress") as? Double, progress >= 1
    else { return nil }
    return Place(field: field, letters: letters, start: selection.location, selected: selection.length)
  }

  /// Whether a part of a program computes something long, or waits for its memory from the disk, and so may still have keys
  /// before it that it has not looked at. A browser has a process for each page. Takes a quarter of a second. True if
  /// nobody knows.
  static func isBusy(_ program: pid_t) -> Bool {
    var parts = [pid_t](repeating: 0, count: 1000)
    let count = proc_listchildpids(program, &parts, Int32(parts.count * MemoryLayout<pid_t>.size))
    // Without parts it is no browser, or somebody else has started them
    guard count > 0 else { return true }
    parts = parts.prefix(Int(count)) + [program]
    let (before, start) = (parts.map(work), mach_absolute_time())
    usleep(250_000)
    let half = (mach_absolute_time() - start) / 2
    return zip(parts, before).contains { part, before in
      // One that has ended has nothing before it
      guard let before, let now = work(of: part) else { return false }
      return now.time > before.time + half || now.reads > before.reads
    }
  }

  /// How long a process has computed until now, in the unit of `mach_absolute_time`, and how often it had to read a part
  /// of its memory from the disk
  private static func work(of process: pid_t) -> (time: UInt64, reads: UInt64)? {
    var usage = rusage_info_v0()
    let status = withUnsafeMutablePointer(to: &usage) {
      $0.withMemoryRebound(to: rusage_info_t?.self, capacity: 1) { proc_pid_rusage(process, RUSAGE_INFO_V0, $0) }
    }
    return status == 0 ? (usage.ri_user_time + usage.ri_system_time, usage.ri_pageins) : nil
  }
}

extension AXUIElement {
  fileprivate func isSettable(_ name: String) -> Bool {
    var isSettable = DarwinBoolean(false)
    return AXUIElementIsAttributeSettable(self, name as CFString, &isSettable) == .success && isSettable.boolValue
  }

  /// The answer to a question about a place in a text
  fileprivate func value(_ name: String, for parameter: CFTypeRef) -> CFTypeRef? {
    var value: CFTypeRef?
    return AXUIElementCopyParameterizedAttributeValue(self, name as CFString, parameter, &value) == .success ? value : nil
  }

  fileprivate func value(_ name: String) -> CFTypeRef? {
    var value: CFTypeRef?
    return AXUIElementCopyAttributeValue(self, name as CFString, &value) == .success ? value : nil
  }

  func string(_ name: String) -> String? {
    let value = value(name)
    return value as? String ?? (value as? URL)?.absoluteString
  }

  func element(_ name: String) -> AXUIElement? {
    guard let value = value(name), CFGetTypeID(value) == AXUIElementGetTypeID() else { return nil }
    return (value as! AXUIElement)
  }

  fileprivate var field: Target.Field {
    if string(kAXSubroleAttribute) == kAXSecureTextFieldSubrole { return .secure }
    guard let role = string(kAXRoleAttribute) else { return .unknown }
    if [kAXTextFieldRole, kAXTextAreaRole, kAXComboBoxRole].contains(role) { return .text }
    if isSettable(kAXSelectedTextRangeAttribute) { return .text }
    // A page that can be changed as a whole, such as a message in Mail
    if role == "AXWebArea" && isSettable(kAXValueAttribute) { return .text }
    let others = [
      kAXButtonRole, kAXCheckBoxRole, kAXRadioButtonRole, kAXPopUpButtonRole, kAXSliderRole, kAXImageRole, kAXListRole,
      kAXOutlineRole, kAXTableRole, kAXBrowserRole,
      // The page itself, not a field in it
      "AXWebArea",
    ]
    return others.contains(role) ? .other : .unknown
  }

  /// The page around this element, in a browser. An editor often sits in a frame without a real address. `isWhole`: the
  /// way up to the window was seen, so there is no other page around this one.
  fileprivate var page: (address: String, area: AXUIElement, frames: [String], isWhole: Bool)? {
    var current: AXUIElement? = self, page: (address: String, area: AXUIElement)?, frames: [String] = [], isWhole = false
    let end = Date().addingTimeInterval(0.4)
    for _ in 0..<150 {
      guard let element = current, Date() < end else { break }
      let role = element.string(kAXRoleAttribute)
      isWhole = role == kAXWindowRole || role == kAXApplicationRole
      if isWhole { break }
      if role == "AXWebArea", let own = element.string(kAXURLAttribute) {
        if ["http:", "https:", "file:"].contains(where: own.lowercased().hasPrefix) {
          if let page { frames.append(page.address) }
          page = (own, element)
        } else if own.lowercased().contains("-extension://") {
          // Rust decides about it, see has_harmless_name in process.rs
          frames.append(own)
        }
      }
      current = element.element(kAXParentAttribute)
    }
    return page.map { ($0.address, $0.area, frames, isWhole) }
  }

  /// In web pages the text of all paragraphs stands together without breaks, so only that of the paragraph with the
  /// cursor counts there. Nil where nobody knows paragraphs.
  private var paragraphBefore: String? {
    let start = { (range: CFTypeRef?) -> CFTypeRef? in
      guard let range, CFGetTypeID(range) == AXTextMarkerRangeGetTypeID() else { return nil }
      return AXTextMarkerRangeCopyStartMarker(range as! AXTextMarkerRange)
    }
    guard let cursor = start(value("AXSelectedTextMarkerRange")),
      let first = start(value("AXParagraphTextMarkerRangeForTextMarker", for: cursor)),
      let before = value("AXTextMarkerRangeForUnorderedTextMarkers", for: [first, cursor] as CFArray)
    else { return nil }
    return value("AXStringForTextMarkerRange", for: before) as? String
  }

  fileprivate func textBefore(_ length: Int) -> String? {
    guard let before = lettersBefore(length) else { return paragraphBefore.map { "\n" + $0.suffix(length) } }
    guard !before.isEmpty, !before.hasSuffix("\n"), let paragraph = paragraphBefore, paragraph.count < before.count else { return before }
    // The rest is still wanted as context
    let rest = before.hasSuffix(paragraph) ? before.dropLast(paragraph.count) : before[...]
    return rest.hasSuffix("\n") ? before : rest + "\n" + paragraph
  }

  private func lettersBefore(_ length: Int) -> String? {
    guard let range = selection else { return nil }
    let start = max(0, range.location - length)
    return letters(from: start, to: range.location)
  }

  fileprivate func textAfter(_ length: Int) -> String? {
    guard let range = selection, let count = value(kAXNumberOfCharactersAttribute) as? Int else { return nil }
    let start = range.location + range.length
    return letters(from: start, to: min(count, start + length))
  }

  /// Not the whole content, which can be a book
  func firstLetters(_ length: Int) -> String? {
    guard let count = value(kAXNumberOfCharactersAttribute) as? Int, let text = letters(from: 0, to: min(count, length)) else {
      return string(kAXValueAttribute).map { String($0.prefix(length)) }
    }
    return text
  }

  fileprivate var selection: CFRange? {
    guard let selection = value(kAXSelectedTextRangeAttribute), CFGetTypeID(selection) == AXValueGetTypeID() else { return nil }
    var range = CFRange()
    return AXValueGetValue(selection as! AXValue, .cfRange, &range) && range.location >= 0 ? range : nil
  }

  private func letters(from start: Int, to end: Int) -> String? {
    if start >= end { return "" }
    var range = CFRange(location: start, length: end - start)
    return AXValueCreate(.cfRange, &range).flatMap { value(kAXStringForRangeParameterizedAttribute, for: $0) as? String }
  }
}

/// When the user has copied something. macOS only counts the changes, so somebody has to look now and then.
struct CopyTimes {
  /// A copy is seen about so many seconds later, and seems younger by that. So one that was just made is never too old.
  /// A look only asks for a number, and macOS may move it to a moment when the Mac does something anyway.
  static let interval = 1.0
  /// macOS can hold the looks of a program in the background back. After so many seconds nobody knows when a copy was made.
  private static let longestGap = 10.0

  private var count: Int
  private var looked: Date
  /// Nil if the copy was there before anybody looked
  private var copied: Date?

  init(count: Int, now: Date = Date()) { (self.count, looked) = (count, now) }

  /// The clipboard has this count now.
  mutating func look(_ count: Int, now: Date = Date()) {
    if count != self.count { (self.count, copied) = (count, now.timeIntervalSince(looked) <= Self.longestGap ? now : nil) }
    looked = now
  }

  /// Meetily itself has changed the clipboard for a moment. The last copy of the user keeps its time.
  mutating func skip(to count: Int) { self.count = count }

  /// The last copy of the user is gone.
  mutating func forget() { copied = nil }

  func isFresh(within seconds: Double, now: Date = Date()) -> Bool {
    copied.map { now.timeIntervalSince($0) <= seconds } ?? false
  }
}

/// Puts text on the clipboard, and what was there back
final class Clipboard {
  /// Clipboard managers skip what has this type
  static let transient = NSPasteboard.PasteboardType("org.nspasteboard.TransientType")
  static let concealed = NSPasteboard.PasteboardType("org.nspasteboard.ConcealedType")

  /// Gives the content when a program takes it, and so knows that it was taken
  private final class Promise: NSObject, NSPasteboardItemDataProvider {
    let contents: [NSPasteboard.PasteboardType: Data]
    var onTaken: () -> Void = {}
    init(_ contents: [NSPasteboard.PasteboardType: Data]) { self.contents = contents }
    func pasteboard(_ pasteboard: NSPasteboard?, item: NSPasteboardItem, provideDataForType type: NSPasteboard.PasteboardType) {
      if let data = contents[type] { item.setData(data, forType: type) }
      onTaken()
    }
  }

  private let pasteboard: NSPasteboard
  private var saved: [[NSPasteboard.PasteboardType: Data]] = []
  /// Something is there, but macOS does not let Meetily read it. It could not come back.
  private(set) var isUnreadable = false
  /// The last state that is saved or own
  private var known = -1
  private var promise: Promise?
  /// Nobody has copied anything since then
  var isOwn: Bool { pasteboard.changeCount == known }
  /// When a program last took what `write` has put there
  private(set) var taken: Double?
  /// The one whose text is on the clipboard until its old content returns
  private static var waiting: Clipboard?
  /// Nil while no mode wants to know what was copied
  private static var times: CopyTimes?
  private static var watch: Timer?

  init(_ pasteboard: NSPasteboard = .general) {
    self.pasteboard = pasteboard
    if let last = Self.waiting, last.pasteboard == pasteboard, last.known == pasteboard.changeCount {
      // What is there now is the dictation before, not what the user has copied
      (saved, known) = (last.saved, last.known)
    } else {
      save()
    }
  }

  private func save() {
    // The user can copy something else while a slow program still gives the last thing
    for _ in 0..<3 {
      known = pasteboard.changeCount
      var isEmpty = true, isRead = false
      saved = (pasteboard.pasteboardItems ?? []).map { item in
        item.types.reduce(into: [:]) { contents, type in
          let data = item.data(forType: type)
          (isEmpty, isRead) = (false, isRead || data != nil)
          // A mark can be there without any data
          contents[type] = data ?? (type.rawValue.hasPrefix("org.nspasteboard.") ? Data() : nil)
        }
      }
      isUnreadable = !isEmpty && !isRead
      if known == pasteboard.changeCount { break }
    }
    Self.times?.look(known)
  }

  /// What Meetily puts there is no copy of the user.
  private static func put(_ items: [NSPasteboardItem], on pasteboard: NSPasteboard) -> Int {
    let count = pasteboard.clearContents()
    pasteboard.writeObjects(items)
    times?.skip(to: count)
    return count
  }

  /// Looks from now on when something is copied, but not at what it is. Main thread only.
  static func watchCopies(_ isWanted: Bool, of pasteboard: NSPasteboard = .general) {
    guard isWanted != (times != nil) else { return }
    watch?.invalidate()
    (times, watch) = (nil, nil)
    guard isWanted else { return }
    times = CopyTimes(count: pasteboard.changeCount)
    watch = Timer.scheduledTimer(withTimeInterval: CopyTimes.interval, repeats: true) { _ in times?.look(pasteboard.changeCount) }
    watch?.tolerance = CopyTimes.interval / 2
  }

  func write(_ text: String, isTransient: Bool) { write([.string: Data(text.utf8)], isTransient: isTransient) }

  /// As a copied picture, not as a file
  func write(picture: Data, isTransient: Bool) {
    write([.png: picture, .tiff: NSBitmapImageRep(data: picture)?.tiffRepresentation].compactMapValues { $0 }, isTransient: isTransient)
  }

  private func write(_ contents: [NSPasteboard.PasteboardType: Data], isTransient: Bool) {
    // Copied by the user since then
    if pasteboard.changeCount != known { save() }
    let item = NSPasteboardItem(), promise = Promise(contents)
    promise.onTaken = { [weak self] in self?.taken = ProcessInfo.processInfo.systemUptime }
    // In a fixed order: the first is the best
    item.setDataProvider(promise, forTypes: [.string, .png, .tiff].filter { contents[$0] != nil })
    if isTransient { item.setString("", forType: Self.transient) }
    (self.promise, taken) = (promise, nil)
    known = Self.put([item], on: pasteboard)
    Self.waiting = self
  }

  /// For clipboard managers, which skip what is only pasted
  func show(_ text: String) {
    guard isOwn else { return }
    let item = NSPasteboardItem()
    item.setString(text, forType: .string)
    known = Self.put([item], on: pasteboard)
  }

  /// Only copies. What was there is gone.
  static func copy(_ text: String, isTransient: Bool, to pasteboard: NSPasteboard = .general) {
    let item = NSPasteboardItem()
    item.setString(text, forType: .string)
    if isTransient { item.setString("", forType: transient) }
    _ = put([item], on: pasteboard)
    forget()
  }

  /// What the user has copied in the last seconds, also while a dictation is there for a moment. No secrets, and nothing
  /// that nobody thinks of any more. Without `watchCopies` nobody knows how old something is.
  static func copiedText(within seconds: Double, _ pasteboard: NSPasteboard = .general) -> String? {
    times?.look(pasteboard.changeCount)
    guard times?.isFresh(within: seconds) == true else { return nil }
    if let own = waiting, own.pasteboard == pasteboard, own.known == pasteboard.changeCount {
      return own.saved.first { $0[concealed] == nil && $0[.string] != nil }.flatMap { $0[.string].map { String(decoding: $0, as: UTF8.self) } }
    }
    guard pasteboard.types?.contains(concealed) != true else { return nil }
    return pasteboard.string(forType: .string)
  }

  /// The content stays on the clipboard
  static func forget() {
    waiting = nil
    times?.forget()
  }

  /// Not if something was copied in the meantime
  func restore() {
    if Self.waiting === self { Self.waiting = nil }
    guard pasteboard.changeCount == known else { return }
    let items = saved.map { contents in
      let item = NSPasteboardItem()
      for (type, data) in contents { item.setData(data, forType: type) }
      return item
    }
    _ = Self.put(items, on: pasteboard)
  }
}

enum Keyboard {
  /// Tells own key events from those of the user
  static let ownMark: Int64 = 0x4D54_4C59

  /// Command and the key that types this letter, whatever the layout. Main thread only.
  static func press(_ letter: String) { press(key: key(for: letter), flags: .maskCommand) }

  /// How many keys and buttons of the mouse were pressed. macOS counts what `press` sends too.
  static var presses: UInt32 {
    [CGEventType.keyDown, .leftMouseDown, .rightMouseDown, .otherMouseDown].reduce(0) {
      $0 &+ CGEventSource.counterForEventType(.hidSystemState, eventType: $1)
    }
  }

  static func press(key: CGKeyCode, flags: CGEventFlags = []) {
    // Not the state of the real keyboard: the user may still hold Option
    let source = CGEventSource(stateID: .privateState)
    // Return can also be the shortcut that ends the next dictation
    HotKey.ignoring(key: UInt32(key), modifiers: flags.contains(.maskCommand) ? UInt32(cmdKey) : flags.contains(.maskShift) ? UInt32(shiftKey) : 0) {
      KeyWay.send([true, false].compactMap { isDown in
        let event = CGEvent(keyboardEventSource: source, virtualKey: key, keyDown: isDown)
        event?.flags = flags
        event?.setIntegerValueField(.eventSourceUserData, value: ownMark)
        return event
      })
    }
  }

  /// The parts of a text that one event can hold, without cutting a character. A line break stands alone.
  static func parts(_ text: String) -> [String] {
    var parts: [String] = []
    // A tab goes to the next field, and the letters after it would be lost
    for character in text.replacingOccurrences(of: "\r\n", with: "\n").replacingOccurrences(of: "\t", with: "  ") {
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
    KeyWay.send([true, false].compactMap { isDown in
      let event = CGEvent(keyboardEventSource: source, virtualKey: 0, keyDown: isDown)
      event?.keyboardSetUnicodeString(stringLength: letters.count, unicodeString: letters)
      event?.flags = []
      event?.setIntegerValueField(.eventSourceUserData, value: ownMark)
      return event
    })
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

/// A `Target` as JSON, with so many letters before the cursor, and with other texts of the window if they are wanted. Not
/// on the main thread.
@_cdecl("dictation_target")
public func dictationTarget(_ textLength: Int32, _ looksAround: Bool) -> UnsafeMutablePointer<CChar>? {
  json(Target.current(textLength: Int(textLength), looksAround: looksAround))
}

/// The process that gets the keys now, or 0
@_cdecl("dictation_program")
public func dictationProgram() -> Int32 { Focus.program() ?? 0 }

/// Not on the main thread. The text that the user has copied in the last seconds, unless a password manager has marked
/// it as a secret
@_cdecl("dictation_copied_text")
public func dictationCopiedText(_ seconds: Double) -> UnsafeMutablePointer<CChar>? {
  DispatchQueue.main.sync { Clipboard.copiedText(within: seconds).flatMap { strdup($0) } }
}

/// Whether some mode wants to know what was copied
@_cdecl("dictation_watch_copies")
public func dictationWatchCopies(_ isWanted: Bool) {
  DispatchQueue.main.async { Clipboard.watchCopies(isWanted) }
}

/// Not on the main thread. Another number after every copy, without a look at what was copied
@_cdecl("dictation_copy_count")
public func dictationCopyCount() -> Int32 {
  DispatchQueue.main.sync { Int32(truncatingIfNeeded: NSPasteboard.general.changeCount) }
}

/// Whether the user holds Shift now, and nothing with it: that would be a shortcut
@_cdecl("dictation_is_shift_down")
public func dictationIsShiftDown() -> Bool {
  CGEventSource.flagsState(.combinedSessionState).intersection([.maskCommand, .maskAlternate, .maskControl, .maskShift]) == .maskShift
}

@_cdecl("dictation_are_modifiers_down")
public func dictationAreModifiersDown() -> Bool {
  !CGEventSource.flagsState(.combinedSessionState).isDisjoint(with: [.maskCommand, .maskAlternate, .maskControl, .maskShift])
}

/// Only copy
@_cdecl("dictation_copy")
public func dictationCopy(_ text: UnsafePointer<CChar>, _ isTransient: Bool) {
  let text = String(cString: text)
  DispatchQueue.main.async { Clipboard.copy(text, isTransient: isTransient) }
}

/// How an insertion ended, as Rust reads it
enum Ending: Int32 {
  /// The user went to another program. The rest of the text is on the clipboard.
  case left = 0
  case whole = 1
  /// The text is there, but Return or a picture is missing, because the user went to another program
  case unfinished = 2
  /// Nothing took the text from the clipboard. It is still there.
  case ignored = 3
  /// The user has copied something else before the program took the text
  case overtaken = 4
  /// The program does not take pictures. The text is there, and Return was not pressed.
  case withoutPicture = 5
}

/// What goes into one program, piece after piece. If the user goes to another one meanwhile, nothing more is written
/// there: the rest of the text stays on the clipboard.
final class Insertion {
  struct Step {
    /// What is left if the insertion ends before this
    let rest: String
    /// Nobody can tell whether it came to the right program if the user leaves at the same moment
    var isBlind = false
    /// Until the next one
    var pause = 0.05
    /// The next one waits until this was taken from the clipboard
    var clipboard: Clipboard?
    var isPicture = false
    /// Once, if nothing was taken after a while. It looks itself whether that is safe.
    var secondTry: (() -> Void)?
    let run: () -> Void
  }

  /// A program can be busy for a while, but many take no pictures at all
  private static let patience = 4.0, patienceWithPicture = 1.5
  /// A page that has not looked at a key after this time has dropped it, or is busy, which can be seen
  private static let patienceWithKey = 2.0

  private let program: pid_t
  private let isTransient: Bool
  private let done: (Ending) -> Void
  private var last: Step?
  private var isPictureMissing = false
  private var hasTriedAgain = false

  init(into program: pid_t, isTransient: Bool, done: @escaping (Ending) -> Void) {
    (self.program, self.isTransient, self.done) = (program, isTransient, done)
  }

  func run(_ steps: ArraySlice<Step>) {
    guard let step = steps.first else { return done(isPictureMissing ? .withoutPicture : .whole) }
    guard Focus.program() == program else {
      if step.rest.isEmpty { return done(.unfinished) }
      // Better twice than not at all
      Clipboard.copy(last?.isBlind == true ? last!.rest : step.rest, isTransient: isTransient)
      return done(.left)
    }
    step.run()
    last = step
    after(step, since: ProcessInfo.processInfo.systemUptime) { self.run(steps.dropFirst()) }
  }

  private func after(_ step: Step, since start: Double, next: @escaping () -> Void) {
    guard let clipboard = step.clipboard else { return DispatchQueue.main.asyncAfter(deadline: .now() + step.pause, execute: next) }
    if clipboard.taken != nil { return DispatchQueue.main.asyncAfter(deadline: .now() + step.pause, execute: next) }
    if !clipboard.isOwn { return done(.overtaken) }
    let waited = ProcessInfo.processInfo.systemUptime - start
    if step.isPicture && waited > Self.patienceWithPicture {
      isPictureMissing = true
      return next()
    }
    if waited > Self.patience { return done(.ignored) }
    if waited > Self.patienceWithKey && !hasTriedAgain {
      hasTriedAgain = true
      step.secondTry?()
    }
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.02) { self.after(step, since: start, next: next) }
  }

  /// Not if a picture is missing: the user has to know that first
  func pressReturn() -> Step {
    Step(rest: "") { [unowned self] in if !isPictureMissing { Keyboard.press(key: CGKeyCode(kVK_Return)) } }
  }

  static func typing(_ text: String) -> [Step] {
    let parts = Keyboard.parts(text)
    return parts.enumerated().map { index, part in
      // Programs lose letters if all come at once
      Step(rest: parts[index...].joined(), isBlind: true, pause: index + 1 == parts.count ? 0.1 : 0.008) { Keyboard.type(part) }
    }
  }
}

/// Browsers made from Chromium now and then drop Command+V. It is pressed once more only if nothing speaks for a paste that
/// is still on its way, because that would insert the text twice: the browser has not asked for it, is not busy, and has
/// the cursor where it was, in the same field with as many letters, and nobody has pressed anything since. `presses`: before
/// the first Command+V, which is one itself. A page that has stopped without computing cannot be told from one at rest.
private func pasteAgain(into program: pid_t, _ clipboard: Clipboard, at place: Focus.Place, presses: UInt32) {
  DispatchQueue.global(qos: .userInitiated).async {
    guard !Focus.isBusy(program), Focus.place(in: program) == place else { return }
    DispatchQueue.main.async {
      guard clipboard.taken == nil, clipboard.isOwn, Focus.program() == program, Keyboard.presses == presses &+ 1, !IsSecureEventInputEnabled()
      else { return }
      Keyboard.press("v")
    }
  }
}

/// Called once for each insertion, on the main thread, with an `Ending`
public typealias OnDone = @convention(c) (Int32) -> Void

private struct Pasted: Decodable {
  let text: String?
  /// Path of a PNG
  let picture: String?
}

/// Paste texts and pictures, one after another. The parts are JSON: [{"text": "..."}, {"picture": "/path.png"}]
/// `program` is the process that was looked at, so that nothing goes to another one. `triesAgain`: it is known to drop
/// Command+V sometimes. Not on the main thread.
@_cdecl("dictation_paste")
public func dictationPaste(
  _ json: UnsafePointer<CChar>, _ program: Int32, _ keepsClipboard: Bool, _ isTransient: Bool, _ pressesReturn: Bool, _ triesAgain: Bool,
  _ onDone: @escaping OnDone
) {
  let parts = (try? JSONDecoder().decode([Pasted].self, from: Data(bytes: json, count: strlen(json)))) ?? []
  // After the first of several parts everything is different
  let place = triesAgain && parts.count == 1 ? Focus.place(in: program) : nil
  DispatchQueue.main.async {
    let presses = Keyboard.presses
    let clipboard = Clipboard()
    let texts = { (parts: ArraySlice<Pasted>) in parts.compactMap(\.text).joined(separator: "\n\n") }
    let text = texts(parts[...])
    // What macOS does not let Meetily read could not come back
    let types = keepsClipboard && clipboard.isUnreadable && parts.allSatisfy { $0.picture == nil }
    let insertion = Insertion(into: program, isTransient: isTransient) { ending in
      switch ending {
      case _ where types: break
      case .left, .overtaken: break
      case .ignored where !text.isEmpty: if clipboard.isOwn { Clipboard.copy(text, isTransient: isTransient) }
      case _ where keepsClipboard || text.isEmpty && ending != .whole:
        // A few programs take it twice, and clipboard managers look only now and then
        if !isTransient && !text.isEmpty { DispatchQueue.main.asyncAfter(deadline: .now() + 0.4) { clipboard.show(text) } }
        DispatchQueue.main.asyncAfter(deadline: .now() + (isTransient ? 0.7 : 2)) { clipboard.restore() }
      case _ where text.isEmpty: Clipboard.forget()
      // Not only the last part
      default: if clipboard.isOwn { Clipboard.copy(text, isTransient: isTransient) }
      }
      onDone(ending.rawValue)
    }
    var steps = types ? Insertion.typing(text) : parts.enumerated().map { index, part in
      let picture = part.picture.flatMap { FileManager.default.contents(atPath: $0) }
      return Insertion.Step(
        rest: texts(parts[index...]),
        // It is taken by now, but a picture still has to find its place
        pause: parts.count > 1 ? 0.4 : 0.15,
        clipboard: part.text == nil && picture == nil ? nil : clipboard,
        isPicture: part.text == nil,
        secondTry: place.map { place in { pasteAgain(into: program, clipboard, at: place, presses: presses) } }
      ) {
        // Always marked as temporary, so that nobody but the program takes it
        if let text = part.text {
          clipboard.write(text, isTransient: true)
        } else if let picture {
          clipboard.write(picture: picture, isTransient: true)
        } else {
          return
        }
        Keyboard.press("v")
      }
    }
    if pressesReturn { steps.append(insertion.pressReturn()) }
    insertion.run(steps[...])
  }
}

/// Type into the program. The clipboard is not used.
@_cdecl("dictation_type")
public func dictationType(_ text: UnsafePointer<CChar>, _ program: Int32, _ isTransient: Bool, _ pressesReturn: Bool, _ onDone: @escaping OnDone) {
  let steps = Insertion.typing(String(cString: text))
  DispatchQueue.main.async {
    let insertion = Insertion(into: program, isTransient: isTransient) { onDone($0.rawValue) }
    insertion.run((steps + (pressesReturn ? [insertion.pressReturn()] : []))[...])
  }
}
