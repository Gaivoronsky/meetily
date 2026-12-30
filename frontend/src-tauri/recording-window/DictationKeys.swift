// The shortcuts of dictation. Rust gets every press and release.
import AppKit
import Carbon.HIToolbox

public typealias OnKey = @convention(c) (UnsafePointer<CChar>, Int32) -> Void

/// What happened to a key, as Rust reads it
private enum KeyEvent: Int32 {
  case up = 0
  case down = 1
  /// Another key was added: the user wants a shortcut of the program in front, not a dictation
  case mixed = 2
}

private struct NamedShortcut: Decodable, Hashable {
  let name: String
  let keys: String
}

/// A modifier on its own or a button of the mouse. Other programs get it too. Needs the Accessibility permission.
/// "MetaRight*2" is a modifier that is pressed twice, one soon after the other.
private final class LoneKey {
  /// The flag of the modifier, and the bit of its key on this side (NX_DEVICERCMDKEYMASK and its neighbours)
  private static let modifiers: [String: (flag: NSEvent.ModifierFlags, bit: UInt)] = [
    "MetaRight": (.command, 0x10), "AltRight": (.option, 0x40), "ControlRight": (.control, 0x2000),
    "Fn": (.function, NSEvent.ModifierFlags.function.rawValue), "ShiftRight": (.shift, 0x4),
    "MetaLeft": (.command, 0x8), "AltLeft": (.option, 0x20), "ControlLeft": (.control, 0x1),
  ]
  private static let buttons = ["Mouse3": 2, "Mouse4": 3, "Mouse5": 4]

  private var monitors: [Any] = []
  private var isDown = false
  private let needsTwo: Bool
  /// Not for a button of the mouse, and not for Fn, which macOS can turn into a key of its own
  private let countsOthers: Bool
  /// When the first of two presses was
  private var first = -1.0
  /// `others` at the last press
  private var othersAtPress: UInt32 = 0
  /// The second press is the one that counts, and its release
  private var isSecond = false
  /// key.rs has the same
  private static let pause = 0.4
  /// How many keys and clicks there were, without those of Tandem. It also counts what no monitor gets, such as Tab in
  /// Command+Tab: that is no dictation, and twice Command+Tab is not Command twice.
  private var others: UInt32 {
    guard countsOthers else { return 0 }
    return [CGEventType.keyDown, .leftMouseDown, .rightMouseDown].reduce(0) {
      $0 &+ CGEventSource.counterForEventType(.hidSystemState, eventType: $1)
    }
  }
  private let report: (KeyEvent) -> Void
  private let wasTrusted = AXIsProcessTrusted()
  /// The permission is newer than the monitors. macOS may give them nothing, so they are made again.
  var isDeaf: Bool { !wasTrusted && AXIsProcessTrusted() }

  init?(_ name: String, report: @escaping (KeyEvent) -> Void) {
    let keys = name.hasSuffix("*2") ? String(name.dropLast(2)) : name
    needsTwo = keys != name
    countsOthers = keys != "Fn" && Self.modifiers[keys] != nil
    self.report = report
    if let modifier = Self.modifiers[keys] {
      watch([.flagsChanged, .keyDown]) { [unowned self] event in
        if event.type == .keyDown {
          // Not the paste of the last dictation
          if event.cgEvent?.getIntegerValueField(.eventSourceUserData) != Keyboard.ownMark { mix() }
          return
        }
        // Read anew from every event, so that a missed one cannot leave the key pressed for ever
        let others = event.modifierFlags.intersection([.command, .option, .control, .shift]).subtracting(modifier.flag)
        let isPressed = event.modifierFlags.rawValue & modifier.bit != 0
        if isPressed != isDown {
          if !isPressed || others.isEmpty { change(isPressed, isPressed ? .down : .up) }
        } else if !others.isEmpty {
          mix()
        }
      }
    } else if let button = Self.buttons[keys] {
      watch([.otherMouseDown, .otherMouseUp]) { [unowned self] event in
        if event.buttonNumber == button { change(event.type == .otherMouseDown, event.type == .otherMouseDown ? .down : .up) }
      }
    } else {
      return nil
    }
  }

  private func change(_ isDown: Bool, _ event: KeyEvent) {
    let others = self.others, hasOthers = others != othersAtPress
    if isDown { othersAtPress = others } else if hasOthers { mix() }
    self.isDown = isDown
    guard needsTwo else { return report(event) }
    let now = ProcessInfo.processInfo.systemUptime
    if isDown {
      isSecond = now - first < Self.pause && !hasOthers
      first = isSecond ? -1 : now
      if isSecond { report(.down) }
    } else if isSecond {
      isSecond = false
      report(.up)
    }
  }

  /// Another key was pressed
  private func mix() {
    first = -1
    if isDown && (!needsTwo || isSecond) { report(.mixed) }
  }

  private func watch(_ events: NSEvent.EventTypeMask, _ handle: @escaping (NSEvent) -> Void) {
    // The first one hears the other programs, the second one Tandem
    let monitors = [
      NSEvent.addGlobalMonitorForEvents(matching: events, handler: handle),
      NSEvent.addLocalMonitorForEvents(matching: events) { event in
        handle(event)
        return event
      },
    ]
    self.monitors = monitors.compactMap { $0 }
  }

  deinit { monitors.forEach(NSEvent.removeMonitor) }
}

/// Whether the cursor can still be where a dictation has left it: nobody has pressed a key or a button of the mouse since
/// then. Which one it was is not kept, and after the first one nothing is listened to any more.
private enum Untouched {
  private static var monitor: Any?

  static func watch() {
    stop()
    // Only the other programs: a click on the window of Tandem moves no cursor
    monitor = NSEvent.addGlobalMonitorForEvents(matching: [.keyDown, .leftMouseDown, .rightMouseDown, .otherMouseDown]) { event in
      if !isOwn(event) { stop() }
    }
  }

  private static func stop() {
    if let monitor { NSEvent.removeMonitor(monitor) }
    monitor = nil
  }

  /// While somebody hides the keyboard, Tandem does not hear its keys
  static var isSure: Bool { monitor != nil && !IsSecureEventInputEnabled() }

  /// The paste of a dictation, and the shortcuts of the next one
  private static func isOwn(_ event: NSEvent) -> Bool {
    if event.cgEvent?.getIntegerValueField(.eventSourceUserData) == Keyboard.ownMark { return true }
    if event.type == .keyDown { return HotKey.has(event) }
    return event.type == .otherMouseDown && keys.keys.contains { $0.keys == "Mouse\(event.buttonNumber + 1)" }
  }
}

/// Call it before a text is inserted.
@_cdecl("dictation_watch_cursor")
public func dictationWatchCursor() { DispatchQueue.main.async { Untouched.watch() } }

/// Not on the main thread. False if nobody has watched
@_cdecl("dictation_is_untouched")
public func dictationIsUntouched() -> Bool { DispatchQueue.main.sync { Untouched.isSure } }

private struct RefusedShortcut: Encodable {
  let keys: String
  /// macOS uses them itself
  let byMac: Bool
}

/// Which of the combinations in this JSON list Tandem does not get. A key that works alone is no combination. Another program
/// can take a press away without a word, and nobody can ask for that. Not on the main thread.
@_cdecl("dictation_refused_keys")
public func dictationRefusedKeys(_ json: UnsafePointer<CChar>) -> UnsafeMutablePointer<CChar>? {
  let data = Data(bytes: json, count: strlen(json))
  guard let wanted = try? JSONDecoder().decode([String].self, from: data) else { return nil }
  let refused = DispatchQueue.main.sync {
    let ofMac = HotKey.usedByMac()
    return wanted.compactMap { keys -> RefusedShortcut? in
      guard let shortcut = Shortcut(keys) else { return nil }
      let byMac = ofMac.contains { $0.key == shortcut.key && $0.modifiers == shortcut.modifiers }
      return byMac || !HotKey.isPossible(shortcut) ? RefusedShortcut(keys: keys, byMac: byMac) : nil
    }
  }
  return (try? JSONEncoder().encode(refused)).flatMap { String(data: $0, encoding: .utf8) }.flatMap { strdup($0) }
}

private var keys: [NamedShortcut: AnyObject] = [:]
/// Everything that was asked for, also what macOS has refused
private var wantedKeys: (list: [NamedShortcut], onKey: OnKey)?

/// Asks again for what macOS has refused: the keys can be free now, because the recording window has got other ones. Main
/// thread only.
func listenToMissingKeys() {
  guard let (list, onKey) = wantedKeys else { return }
  for wanted in list where keys[wanted] == nil {
    let report = { (event: KeyEvent) in wanted.name.withCString { onKey($0, event.rawValue) } }
    if let lone = LoneKey(wanted.keys, report: report) {
      keys[wanted] = lone
    } else if let shortcut = Shortcut(wanted.keys) {
      keys[wanted] = HotKey(key: shortcut.key, modifiers: shortcut.modifiers, released: { report(.up) }) { report(.down) }
      if keys[wanted] == nil { NSLog("Dictation: macOS refused the shortcut %@", wanted.keys) }
    }
  }
}

/// A JSON list of names and combinations like "alt+Space". It replaces the last one.
@_cdecl("dictation_keys")
public func dictationKeys(_ json: UnsafePointer<CChar>, _ onKey: @escaping OnKey) {
  let data = Data(bytes: json, count: strlen(json))
  DispatchQueue.main.async {
    guard let wanted = try? JSONDecoder().decode([NamedShortcut].self, from: data) else { return }
    // The old ones go first: macOS gives a combination only once. The others stay, because one of them
    // may be held down now, and its release must arrive.
    keys = keys.filter { wanted.contains($0.key) && ($0.value as? LoneKey)?.isDeaf != true }
    wantedKeys = (wanted, onKey)
    listenToMissingKeys()
    Controller.shared.listenToToggle()
  }
}
