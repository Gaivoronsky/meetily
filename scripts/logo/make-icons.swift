// Makes the icons of the app out of the pictures in this folder. macOS only, with nothing to install:
//
//   swift scripts/logo/make-icons.swift
//
// app-icon-1024.png is the icon as a full square, small.svg the mark on a grid of 14 for 16 to 32 px, 3d-512.png and
// flat.svg the mark on dark and on light grounds.
import AppKit
import SwiftUI

let folder = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
let root = folder.deletingLastPathComponent().deletingLastPathComponent()
let icons = root.appendingPathComponent("frontend/src-tauri/icons")
let pages = root.appendingPathComponent("frontend/public")

func source(_ name: String) -> CGImage {
  // A vector picture has no size of its own that is large enough
  let picture = NSImage(contentsOf: folder.appendingPathComponent(name))!
  var frame = CGRect(x: 0, y: 0, width: 1024, height: 1024)
  if name.hasSuffix(".svg") { picture.size = frame.size }
  return picture.cgImage(forProposedRect: &frame, context: nil, hints: nil)!
}

let art = source("app-icon-1024.png")
let threeD = source("3d-512.png")
let small = NSImage(contentsOf: folder.appendingPathComponent("small.svg"))!

/// RGBA with 8 bits: Tauri takes nothing else.
func draw(_ side: Int, _ paint: (CGContext) -> Void) -> CGImage {
  let context = CGContext(
    data: nil, width: side, height: side, bitsPerComponent: 8, bytesPerRow: side * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!,
    bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
  context.interpolationQuality = .high
  paint(context)
  return context.makeImage()!
}

/// The mark on the grid of 14, in one color
func mark(_ context: CGContext, in frame: CGRect, color: NSColor) {
  let side = Int(frame.width)
  let shape = draw(side) { context in
    NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: false)
    small.draw(in: CGRect(x: 0, y: 0, width: side, height: side))
    context.setBlendMode(.sourceIn)
    context.setFillColor(color.cgColor)
    context.fill(CGRect(x: 0, y: 0, width: side, height: side))
  }
  context.draw(shape, in: frame)
}

/// The icon in a tile with round corners. `margin` is empty on each side, `radius` a part of the side of the tile.
func tile(_ side: Int, margin: CGFloat, radius: CGFloat, hasShadow: Bool) -> CGImage {
  draw(side) { context in
    let size = CGFloat(side)
    let frame = CGRect(x: 0, y: 0, width: size, height: size).insetBy(dx: margin, dy: margin)
    let shape = RoundedRectangle(cornerRadius: frame.width * radius, style: .continuous).path(in: frame).cgPath
    if hasShadow {
      context.saveGState()
      context.setShadow(offset: CGSize(width: 0, height: -size * 0.01), blur: size * 0.02, color: NSColor.black.withAlphaComponent(0.3).cgColor)
      context.addPath(shape)
      context.setFillColor(.black)
      context.fillPath()
      context.restoreGState()
    }
    context.addPath(shape)
    context.clip()
    // The light and dark parts of the big picture are only a blur there
    if side > 64 { return context.draw(art, in: frame) }
    let ground = [NSColor(srgbRed: 0.19, green: 0.19, blue: 0.19, alpha: 1), .black].map(\.cgColor) as CFArray
    let shade = CGGradient(colorsSpace: CGColorSpace(name: CGColorSpace.sRGB)!, colors: ground, locations: [0, 1])!
    context.drawLinearGradient(shade, start: CGPoint(x: 0, y: frame.maxY), end: CGPoint(x: 0, y: frame.minY), options: [])
    // Whole pixels for each step of the grid, and half ones where there is no room for that
    let step = max((frame.width * 0.7 / 14).rounded(.down), 0.75)
    let inside = (step * 14 / 2).rounded() * 2
    let edge = ((size - inside) / 2).rounded()
    mark(context, in: CGRect(x: edge, y: edge, width: inside, height: inside), color: .white)
  }
}

/// The usual form of icons on macOS: 824 of 1024 pixels, and transparent around it
/// https://developer.apple.com/design/human-interface-guidelines/app-icons
func macIcon(_ side: Int) -> CGImage {
  let margin = (CGFloat(side) * 100 / 1024).rounded(.down)
  return tile(side, margin: margin, radius: 185.4 / 824, hasShadow: side > 32)
}

/// For Windows and Linux, up to the edge
func fullIcon(_ side: Int) -> CGImage { tile(side, margin: 0, radius: 0.18, hasShadow: false) }

func png(_ picture: CGImage) -> Data { NSBitmapImageRep(cgImage: picture).representation(using: .png, properties: [:])! }

func write(_ picture: CGImage, _ name: String, in place: URL = icons) throws { try png(picture).write(to: place.appendingPathComponent(name)) }

/// Windows reads only the one with 256 pixels as PNG everywhere, the others as a bitmap: rows from the bottom, blue first,
/// then a mask of one bit that nobody needs any more. https://learn.microsoft.com/windows/win32/menurc/about-icons
func ico(_ sides: [Int]) -> Data {
  func bytes(_ numbers: [Int], _ size: Int) -> Data { Data(numbers.flatMap { number in (0..<size).map { UInt8(number >> ($0 * 8) & 255) } }) }
  let pictures = sides.map { side -> Data in
    let picture = fullIcon(side)
    if side == 256 { return png(picture) }
    let plain = NSBitmapImageRep(cgImage: picture)
    var data = bytes([40, side, side * 2], 4) + bytes([1, 32], 2) + bytes([0, 0, 0, 0, 0, 0], 4)
    for y in (0..<side).reversed() {
      for x in 0..<side {
        let color = plain.colorAt(x: x, y: y)!
        data += bytes([color.blueComponent, color.greenComponent, color.redComponent, color.alphaComponent].map { Int(($0 * 255).rounded()) }, 1)
      }
    }
    return data + Data(count: (side + 31) / 32 * 4 * side)
  }
  var start = 6 + 16 * sides.count
  var head = bytes([0, 1, sides.count], 2)
  for (side, data) in zip(sides, pictures) {
    head += bytes([side & 255, side & 255, 0, 0], 1) + bytes([1, 32], 2) + bytes([data.count, start], 4)
    start += data.count
  }
  return pictures.reduce(head, +)
}

// The app on macOS
let set = FileManager.default.temporaryDirectory.appendingPathComponent("\(UUID().uuidString).iconset")
try FileManager.default.createDirectory(at: set, withIntermediateDirectories: true)
for side in [16, 32, 128, 256, 512] {
  try write(macIcon(side), "icon_\(side)x\(side).png", in: set)
  try write(macIcon(side * 2), "icon_\(side)x\(side)@2x.png", in: set)
}
let icns = icons.appendingPathComponent("app_icon.icns")
let iconutil = try Process.run(URL(fileURLWithPath: "/usr/bin/iconutil"), arguments: ["-c", "icns", set.path, "-o", icns.path])
iconutil.waitUntilExit()
guard iconutil.terminationStatus == 0 else { exit(1) }
try FileManager.default.removeItem(at: set)

// Windows and Linux
for side in [16, 32, 128, 256, 512] { try write(fullIcon(side), side == 32 || side == 128 ? "\(side)x\(side).png" : "icon_\(side)x\(side).png") }
try write(fullIcon(1024), "icon.png")
try ico([16, 24, 32, 48, 64, 256]).write(to: icons.appendingPathComponent("app_icon.ico"))

// The icon in the menu bar: 18 points high, and the mark with 14 of them. macOS gives it its color.
try write(draw(36) { mark($0, in: CGRect(x: 4, y: 4, width: 28, height: 28), color: .black) }, "menu_bar.png")

// The interface
try write(draw(256) { $0.draw(threeD, in: CGRect(x: 0, y: 0, width: 256, height: 256)) }, "logo-3d.png", in: pages)
try Data(contentsOf: folder.appendingPathComponent("flat.svg")).write(to: pages.appendingPathComponent("logo-flat.svg"))
