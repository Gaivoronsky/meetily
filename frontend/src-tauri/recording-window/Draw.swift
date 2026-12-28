// Drawing on the screen during a dictation: Left Shift twice starts one, holding it draws, and what was drawn on
// comes into the text as a picture. Needs the permissions for Accessibility and for recording the screen.
import AppKit
import ScreenCaptureKit
import SwiftUI

/// Recognizes two quick taps of a modifier, and holding it. Knows nothing about events, so it can be tested.
struct ShiftGesture {
  enum Wish: Equatable { case start, draw, finish, cancel }

  /// A tap is shorter, and the second one follows sooner
  static let tap = 0.25, pause = 0.35

  private var pressed: Double?
  private var lastTap: Double?
  private var isDrawing = false

  mutating func change(isDown: Bool, at time: Double) -> Wish? {
    if isDown {
      pressed = time
      return nil
    }
    guard let began = pressed else { return nil }
    pressed = nil
    if isDrawing {
      isDrawing = false
      return .finish
    }
    guard time - began <= Self.tap else { return nil }
    if let last = lastTap, began - last <= Self.pause {
      lastTap = nil
      return .start
    }
    lastTap = time
    return nil
  }

  /// Another key: the user types capital letters
  mutating func interrupt() -> Wish? {
    let wasDrawing = isDrawing
    (pressed, lastTap, isDrawing) = (nil, nil, false)
    return wasDrawing ? .cancel : nil
  }

  /// Call it some time after a press
  mutating func look(at time: Double) -> Wish? {
    guard let began = pressed, !isDrawing, time - began > Self.tap else { return nil }
    isDrawing = true
    lastTap = nil
    return .draw
  }
}

/// The lines of one drawing, in points of the screen from its lower left corner
struct Drawing {
  static let color = NSColor(red: 1, green: 0.33, blue: 0.22, alpha: 1)
  static let width = 4.0

  private(set) var lines: [[CGPoint]] = []

  mutating func begin(_ point: CGPoint) { lines.append([point]) }
  mutating func add(_ point: CGPoint) {
    guard let last = lines.last?.last else { return begin(point) }
    if hypot(point.x - last.x, point.y - last.y) > 1.5 { lines[lines.count - 1].append(point) }
  }

  /// Round corners: the curve goes through the middles of the short pieces
  var path: CGPath {
    let path = CGMutablePath()
    for line in lines {
      path.move(to: line[0])
      if line.count == 1 { path.addLine(to: CGPoint(x: line[0].x + 0.1, y: line[0].y)) }
      for (point, next) in zip(line.dropFirst(), line.dropFirst(2)) {
        path.addQuadCurve(to: CGPoint(x: (point.x + next.x) / 2, y: (point.y + next.y) / 2), control: point)
      }
      if line.count > 1, let last = line.last { path.addLine(to: last) }
    }
    return path
  }

  /// What the picture shows: the drawing with something around it, at least so big that one sees what it is about
  func area(in screen: CGRect) -> CGRect {
    let drawn = path.boundingBoxOfPath
    var area = drawn.insetBy(dx: -max(60, (360 - drawn.width) / 2), dy: -max(60, (220 - drawn.height) / 2))
    area.size.width = min(area.width, screen.width)
    area.size.height = min(area.height, screen.height)
    area.origin.x = min(max(area.minX, 0), screen.width - area.width)
    area.origin.y = min(max(area.minY, 0), screen.height - area.height)
    return area.integral
  }

  func paint(in context: CGContext) {
    context.setLineCap(.round)
    context.setLineJoin(.round)
    // A light edge, so that the line stands out from everything
    for (color, width) in [(CGColor(gray: 1, alpha: 0.75), Self.width + 3), (Self.color.cgColor, Self.width)] {
      context.setStrokeColor(color)
      context.setLineWidth(width)
      context.addPath(path)
      context.strokePath()
    }
  }
}

/// Covers one screen while the key is held
final class Canvas: NSPanel {
  private(set) var drawing = Drawing()
  private let view = CanvasView()

  init(screen: NSScreen) {
    super.init(contentRect: screen.frame, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
    level = .screenSaver
    collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary, .ignoresCycle]
    isReleasedWhenClosed = false
    hidesOnDeactivate = false
    canHide = false
    isOpaque = false
    // Not quite clear: macOS gives clicks on clear places to the window below
    backgroundColor = NSColor(white: 0, alpha: 0.005)
    hasShadow = false
    animationBehavior = .none
    view.frame = CGRect(origin: .zero, size: screen.frame.size)
    contentView = view
    setFrame(screen.frame, display: false)
  }

  override var canBecomeKey: Bool { false }

  override func sendEvent(_ event: NSEvent) {
    switch event.type {
    case .leftMouseDown: drawing.begin(event.locationInWindow)
    case .leftMouseDragged: drawing.add(event.locationInWindow)
    case .leftMouseUp, .mouseMoved: break
    default: return super.sendEvent(event)
    }
    NSCursor.crosshair.set()
    view.drawing = drawing
  }

  /// The lines go, and a frame shows for a moment what the picture has.
  func fade(showing area: CGRect?) {
    ignoresMouseEvents = true
    view.frameArea = area
    NSAnimationContext.runAnimationGroup { context in
      context.duration = area == nil || isMotionReduced ? 0.12 : 0.45
      context.timingFunction = CAMediaTimingFunction(name: .easeIn)
      animator().alphaValue = 0
    } completionHandler: { [self] in orderOut(nil) }
  }
}

final class CanvasView: NSView {
  var drawing = Drawing() { didSet { needsDisplay = true } }
  var frameArea: CGRect? { didSet { needsDisplay = true } }

  override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
  override func resetCursorRects() { addCursorRect(bounds, cursor: .crosshair) }

  override func draw(_ dirty: NSRect) {
    guard let context = NSGraphicsContext.current?.cgContext else { return }
    if let frameArea {
      context.setStrokeColor(CGColor(gray: 1, alpha: 0.9))
      context.setLineWidth(2)
      context.addPath(CGPath(roundedRect: frameArea.insetBy(dx: 1, dy: 1), cornerWidth: 10, cornerHeight: 10, transform: nil))
      context.strokePath()
    }
    if !drawing.lines.isEmpty { drawing.paint(in: context) }
  }
}

final class Draw {
  static let shared = Draw()

  var onEvent: (String) -> Void = { _ in }
  private var monitors: [Any] = []
  private var gesture = ShiftGesture()
  private var isDown = false
  private var isDictating = false
  private var canvas: Canvas?
  private var began = 0.0
  private var count = 0

  func set(isOn: Bool, isDictating: Bool) {
    self.isDictating = isDictating
    if !isDictating { drop() }
    if isOn == !monitors.isEmpty { return }
    monitors.forEach(NSEvent.removeMonitor)
    monitors = []
    gesture = ShiftGesture()
    if isOn { watch() }
  }

  private func watch() {
    let events: NSEvent.EventTypeMask = [.flagsChanged, .keyDown]
    let handle = { [weak self] (event: NSEvent) in
      // Not the paste of the last dictation
      guard let self, event.cgEvent?.getIntegerValueField(.eventSourceUserData) != Keyboard.ownMark else { return }
      // NX_DEVICELSHIFTKEYMASK
      let now = event.modifierFlags.rawValue & 0x02 != 0
      let others = event.modifierFlags.intersection([.command, .option, .control])
      if event.type == .keyDown || !others.isEmpty {
        self.follow(self.gesture.interrupt())
      } else if now != self.isDown {
        self.follow(self.gesture.change(isDown: now, at: event.timestamp))
        if now { self.lookLater() }
      }
      self.isDown = now
    }
    monitors = [
      NSEvent.addGlobalMonitorForEvents(matching: events, handler: handle),
      NSEvent.addLocalMonitorForEvents(matching: events) { event in
        handle(event)
        return event
      },
    ].compactMap { $0 }
  }

  private func lookLater() {
    DispatchQueue.main.asyncAfter(deadline: .now() + ShiftGesture.tap + 0.02) { [weak self] in
      guard let self, self.isDictating else { return }
      self.follow(self.gesture.look(at: ProcessInfo.processInfo.systemUptime))
    }
  }

  private func follow(_ wish: ShiftGesture.Wish?) {
    switch wish {
    case .start: if !isDictating { send(["type": "start"]) }
    case .draw: open()
    case .finish:
      let age = ProcessInfo.processInfo.systemUptime - began
      if let number = finish() { send(["type": "drawn", "number": number, "age": age]) }
    case .cancel: drop()
    case nil: break
    }
  }

  func open() {
    guard let screen = NSScreen.screens.first(where: { NSMouseInRect(NSEvent.mouseLocation, $0.frame, false) }) else { return }
    drop()
    let canvas = Canvas(screen: screen)
    self.canvas = canvas
    began = ProcessInfo.processInfo.systemUptime
    canvas.orderFrontRegardless()
    NSCursor.crosshair.set()
  }

  private func drop() {
    canvas?.fade(showing: nil)
    canvas = nil
  }

  /// Takes the picture, which comes a moment later under the number that is returned. Nil if nothing was drawn.
  func finish() -> Int? {
    guard let canvas else { return nil }
    self.canvas = nil
    guard !canvas.drawing.lines.isEmpty, let screen = canvas.screen else {
      canvas.fade(showing: nil)
      return nil
    }
    count += 1
    let number = count, drawing = canvas.drawing, area = drawing.area(in: canvas.frame)
    Task { @MainActor in
      let picture = await Self.picture(of: area, on: screen, with: drawing)
      canvas.fade(showing: picture == nil ? nil : area)
      let file = FileManager.default.temporaryDirectory.appendingPathComponent("meetily-\(UUID().uuidString).png")
      let isWritten = picture.map { (try? $0.write(to: file)) != nil } ?? false
      if !isWritten { NSLog("Dictation: no picture of the screen") }
      send(["type": "shot", "number": number, "path": isWritten ? file.path : NSNull()])
    }
    return number
  }

  /// A PNG of this part of the screen, without the windows of Meetily, with the drawing on it
  static func picture(of area: CGRect, on screen: NSScreen, with drawing: Drawing) async -> Data? {
    guard let content = try? await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true),
      let number = screen.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? CGDirectDisplayID,
      let display = content.displays.first(where: { $0.displayID == number })
    else { return nil }
    let own = content.applications.filter { $0.processID == getpid() }
    let filter = SCContentFilter(display: display, excludingApplications: own, exceptingWindows: [])
    let scale = screen.backingScaleFactor, settings = SCStreamConfiguration()
    // From the upper left corner there
    settings.sourceRect = CGRect(x: area.minX, y: screen.frame.height - area.maxY, width: area.width, height: area.height)
    settings.width = Int(area.width * scale)
    settings.height = Int(area.height * scale)
    settings.showsCursor = false
    guard let image = try? await SCScreenshotManager.captureImage(contentFilter: filter, configuration: settings),
      let context = CGContext(
        data: nil, width: image.width, height: image.height, bitsPerComponent: 8, bytesPerRow: 0,
        space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
    else { return nil }
    context.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
    context.scaleBy(x: scale, y: scale)
    context.translateBy(x: -area.minX, y: -area.minY)
    drawing.paint(in: context)
    return context.makeImage().flatMap { NSBitmapImageRep(cgImage: $0).representation(using: .png, properties: [:]) }
  }

  private func send(_ event: [String: Any]) {
    guard let json = try? JSONSerialization.data(withJSONObject: event) else { return }
    onEvent(String(decoding: json, as: UTF8.self))
  }
}

@_cdecl("draw_start")
public func drawStart(_ onEvent: @escaping OnEvent) {
  DispatchQueue.main.async { Draw.shared.onEvent = { json in json.withCString(onEvent) } }
}

@_cdecl("draw_set")
public func drawSet(_ isOn: Bool, _ isDictating: Bool) {
  DispatchQueue.main.async { Draw.shared.set(isOn: isOn, isDictating: isDictating) }
}

/// The dictation ends: what is being drawn now still belongs to it. Returns the number of its picture, or 0.
/// Not on the main thread.
@_cdecl("draw_finish")
public func drawFinish() -> Int32 { DispatchQueue.main.sync { Int32(Draw.shared.finish() ?? 0) } }

/// Whether Meetily may take pictures of the screen. With `ask`, macOS shows its question the first time.
@_cdecl("draw_is_allowed")
public func drawIsAllowed(_ ask: Bool) -> Bool { ask ? CGRequestScreenCaptureAccess() : CGPreflightScreenCaptureAccess() }
