// The last part of the way of an own key. macOS can give the keys to its window manager although the window of a program is in
// front, for example if the program has come there without a click. Stage Manager need not be on. The text would be lost then.
import AppKit

enum KeyWay {
  private static var program: pid_t?
  private static var watch: CFMachPort?
  private static var last = 0

  /// Main thread only
  static func send(_ events: [CGEvent]) {
    program = Focus.program()
    startWatching()
    events.forEach { $0.post(tap: .cghidEventTap) }
  }

  /// Only as long as own keys are on their way: those of the user pass here too.
  private static func startWatching() {
    if watch == nil {
      let types = [CGEventType.keyDown, .keyUp].reduce(CGEventMask(0)) { $0 | 1 << $1.rawValue }
      // The last place before the programs, where macOS has already decided who gets the key
      watch = CGEvent.tapCreate(
        tap: .cgAnnotatedSessionEventTap, place: .tailAppendEventTap, options: .defaultTap, eventsOfInterest: types,
        callback: { _, _, event, _ in KeyWay.isLost(event) ? nil : Unmanaged.passUnretained(event) }, userInfo: nil)
      guard let watch else { return }
      CFRunLoopAddSource(CFRunLoopGetMain(), CFMachPortCreateRunLoopSource(nil, watch, 0), .commonModes)
    }
    guard let watch else { return }
    CGEvent.tapEnable(tap: watch, enable: true)
    last += 1
    let own = last
    DispatchQueue.main.asyncAfter(deadline: .now() + 1) { if own == last { CGEvent.tapEnable(tap: watch, enable: false) } }
  }

  /// Whether the key would have reached nobody. The program gets it directly then.
  private static func isLost(_ event: CGEvent) -> Bool {
    guard event.getIntegerValueField(.eventSourceUserData) == Keyboard.ownMark, let program, Focus.program() == program else { return false }
    let receiver = pid_t(event.getIntegerValueField(.eventTargetUnixProcessID))
    guard receiver != program, NSRunningApplication(processIdentifier: receiver)?.bundleIdentifier == "com.apple.WindowManager" else { return false }
    event.copy()?.postToPid(program)
    return true
  }
}
