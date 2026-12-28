// The menu of macOS with the programs that can take a file: AirDrop, Mail, Messages, Notes and others.
import AppKit

@_cdecl("share_file")
public func shareFile(_ path: UnsafePointer<CChar>) {
  let file = URL(fileURLWithPath: String(cString: path))
  DispatchQueue.main.async {
    guard let window = NSApp.keyWindow ?? NSApp.mainWindow, let view = window.contentView else { return }
    // Where the user has just clicked
    let mouse = view.convert(window.mouseLocationOutsideOfEventStream, from: nil)
    // Unless the menu was used by the keyboard, and the mouse is somewhere else
    let place = view.bounds.contains(mouse) ? mouse : CGPoint(x: view.bounds.midX, y: view.bounds.midY)
    NSSharingServicePicker(items: [file]).show(relativeTo: CGRect(origin: place, size: CGSize(width: 1, height: 1)), of: view, preferredEdge: .minY)
  }
}
