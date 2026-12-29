// Command-Q, the Dock and the end of the session ask here before the app ends. Tauri hears of them only afterwards.
import AppKit

/// Returns whether that works. The answer is no while a meeting is recorded or saved, see src/quit.rs.
@_cdecl("quit_ask_first")
public func quitAskFirst(_ mayQuit: @escaping @convention(c) () -> Bool) -> Bool {
  guard let delegate = NSApp.delegate else { return false }
  let answer: @convention(block) (AnyObject, NSApplication) -> UInt = { _, _ in
    let reply: NSApplication.TerminateReply = mayQuit() ? .terminateNow : .terminateCancel
    return reply.rawValue
  }
  // The delegate is the one of Tauri, and it has no such method
  let asked = #selector(NSApplicationDelegate.applicationShouldTerminate(_:))
  let isAdded = class_addMethod(type(of: delegate as AnyObject), asked, imp_implementationWithBlock(answer), "Q@:@")
  // macOS may have looked before what the delegate can do
  if isAdded { NSApp.delegate = delegate }
  return isAdded
}
