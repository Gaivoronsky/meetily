// A file that the user drags out of the window: into the Finder, a mail or a chat.
import AppKit

private final class DragSource: NSObject, NSDraggingSource {
  static let shared = DragSource()

  /// Always a copy: the file is a temporary one. Meetily itself has no use for it.
  func draggingSession(_ session: NSDraggingSession, sourceOperationMaskFor context: NSDraggingContext) -> NSDragOperation {
    context == .outsideApplication ? .copy : []
  }
}

/// The web page has begun a drag and handed it over, so the mouse button is down.
/// https://developer.apple.com/documentation/appkit/nsview/begindraggingsession(with:event:source:)
@_cdecl("drag_file")
public func dragFile(_ path: UnsafePointer<CChar>) {
  let file = URL(fileURLWithPath: String(cString: path))
  DispatchQueue.main.async {
    // While the file was written, the user can have let it go. It would stick to the pointer then.
    guard NSEvent.pressedMouseButtons & 1 == 1 else { return }
    let current = NSApp.currentEvent.flatMap { [.leftMouseDown, .leftMouseDragged].contains($0.type) ? $0 : nil }
    guard let window = current?.window ?? NSApp.mainWindow, let view = window.contentView else { return }
    let mouse = window.mouseLocationOutsideOfEventStream
    // The last event can be another one, such as a key
    let event = current ?? NSEvent.mouseEvent(
      with: .leftMouseDragged, location: mouse, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
      windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)
    guard let event else { return }
    let item = NSDraggingItem(pasteboardWriter: file as NSURL)
    // The distance of the icon from the pointer counts from the place of the event
    let place = view.convert(event.locationInWindow, from: nil)
    let icon = NSWorkspace.shared.icon(forFile: file.path)
    item.setDraggingFrame(CGRect(x: place.x - 24, y: place.y - 24, width: 48, height: 48), contents: icon)
    view.beginDraggingSession(with: [item], event: event, source: DragSource.shared)
  }
}
