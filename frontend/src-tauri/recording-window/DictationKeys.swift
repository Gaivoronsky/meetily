// The shortcuts of dictation. Rust gets every press and release.
import AppKit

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
  /// The flag of the modifier, and the bit of its right key (NX_DEVICERCMDKEYMASK and its neighbours)
  private static let modifiers: [String: (flag: NSEvent.ModifierFlags, bit: UInt)] = [
    "MetaRight": (.command, 0x10), "AltRight": (.option, 0x40), "ControlRight": (.control, 0x2000),
    "Fn": (.function, NSEvent.ModifierFlags.function.rawValue), "ShiftRight": (.shift, 0x4),
  ]
  private static let buttons = ["Mouse3": 2, "Mouse4": 3, "Mouse5": 4]

  private var monitors: [Any] = []
  private var isDown = false
  private let needsTwo: Bool
  /// When the first of two presses was
  private var first = -1.0
  /// The second press is the one that counts, and its release
  private var isSecond = false
  private static let pause = 0.4
  private let report: (KeyEvent) -> Void

  init?(_ name: String, report: @escaping (KeyEvent) -> Void) {
    let keys = name.hasSuffix("*2") ? String(name.dropLast(2)) : name
    needsTwo = keys != name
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
    self.isDown = isDown
    guard needsTwo else { return report(event) }
    let now = ProcessInfo.processInfo.systemUptime
    if isDown {
      isSecond = now - first < Self.pause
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
    // The first one hears the other programs, the second one Meetily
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

private var keys: [NamedShortcut: AnyObject] = [:]

/// A JSON list of names and combinations like "alt+Space". It replaces the last one.
@_cdecl("dictation_keys")
public func dictationKeys(_ json: UnsafePointer<CChar>, _ onKey: @escaping OnKey) {
  let data = Data(bytes: json, count: strlen(json))
  DispatchQueue.main.async {
    guard let wanted = try? JSONDecoder().decode([NamedShortcut].self, from: data) else { return }
    // The old ones go first: macOS gives a combination only once. The others stay, because one of them
    // may be held down now, and its release must arrive.
    keys = keys.filter { wanted.contains($0.key) }
    for wanted in wanted where keys[wanted] == nil {
      let report = { (event: KeyEvent) in wanted.name.withCString { onKey($0, event.rawValue) } }
      if let lone = LoneKey(wanted.keys, report: report) {
        keys[wanted] = lone
      } else if let shortcut = Shortcut(wanted.keys) {
        keys[wanted] = HotKey(key: shortcut.key, modifiers: shortcut.modifiers, released: { report(.up) }) { report(.down) }
        if keys[wanted] == nil { NSLog("Dictation: macOS refused the shortcut %@", wanted.keys) }
      }
    }
  }
}
