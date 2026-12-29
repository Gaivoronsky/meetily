// The icon in the menu bar with a dot. Without one it is a template picture, which macOS draws light or dark as the menu
// bar is. Such a picture has no colors, so with a dot the mark gets the color of the texts there each time it is drawn.
import AppKit

enum MenuBar {
  /// Both have RGBA with 8 bits and `side` pixels in each direction. The mark counts only by its shape.
  static func icon(mark: Data, dot: Data, side: Int) -> NSImage? {
    guard let mark = picture(mark, side), let dot = picture(dot, side) else { return nil }
    // As high as Tauri makes the template picture
    return NSImage(size: CGSize(width: 18, height: 18), flipped: false) { frame in
      // Its own layer, or the color would fill what is behind the mark too
      let context = NSGraphicsContext.current?.cgContext
      context?.beginTransparencyLayer(auxiliaryInfo: nil)
      mark.draw(in: frame)
      NSColor.labelColor.set()
      frame.fill(using: .sourceIn)
      context?.endTransparencyLayer()
      dot.draw(in: frame)
      return true
    }
  }

  private static func picture(_ pixels: Data, _ side: Int) -> NSImage? {
    guard let provider = CGDataProvider(data: pixels as CFData), let colors = CGColorSpace(name: CGColorSpace.sRGB) else { return nil }
    let image = CGImage(
      width: side, height: side, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: side * 4, space: colors,
      bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.last.rawValue), provider: provider, decode: nil, shouldInterpolate: true, intent: .defaultIntent)
    return image.map { NSImage(cgImage: $0, size: CGSize(width: 18, height: 18)) }
  }
}

/// Main thread. `item` is an NSStatusItem.
@_cdecl("menu_bar_show")
public func menuBarShow(_ item: UnsafeRawPointer, _ mark: UnsafePointer<UInt8>, _ dot: UnsafePointer<UInt8>, _ side: Int32) {
  let size = Int(side * side * 4)
  let icon = MenuBar.icon(mark: Data(bytes: mark, count: size), dot: Data(bytes: dot, count: size), side: Int(side))
  Unmanaged<NSStatusItem>.fromOpaque(item).takeUnretainedValue().button?.image = icon
}
