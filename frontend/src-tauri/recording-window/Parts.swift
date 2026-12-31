import AppKit
import SwiftUI

/// "Reduce motion" in the settings of macOS
var isMotionReduced: Bool { NSWorkspace.shared.accessibilityDisplayShouldReduceMotion }

extension Color {
  /// `brand-ink` of the dark theme: the blue of what is chosen
  static let chosen = Color(red: 0.424, green: 0.706, blue: 1)
}

extension Animation {
  /// Without overshoot, settled after about 350 ms
  static let pill = Animation.spring(response: 0.285, dampingFraction: 1)
  static let arrive = Animation.spring(response: 0.26, dampingFraction: 0.45)
  static let leave = Animation.spring(response: 0.128, dampingFraction: 1)
}

/// Content that comes out of a blur and goes back into it.
struct Blurred: ViewModifier {
  let isHidden: Bool
  var radius: CGFloat = 6

  func body(content: Content) -> some View {
    content.blur(radius: isHidden ? radius : 0).opacity(isHidden ? 0 : 1)
  }
}

extension AnyTransition {
  static let blurred = AnyTransition.modifier(active: Blurred(isHidden: true), identity: Blurred(isHidden: false))
}

/// The dark glass of macOS
struct Glass: NSViewRepresentable {
  let radius: CGFloat

  func makeNSView(context: Context) -> NSVisualEffectView {
    let view = NSVisualEffectView()
    view.material = .hudWindow
    view.state = .active
    view.blendingMode = .behindWindow
    view.wantsLayer = true
    view.layer?.cornerCurve = .continuous
    view.layer?.masksToBounds = true
    view.layer?.cornerRadius = radius
    return view
  }

  func updateNSView(_ view: NSVisualEffectView, context: Context) {}
}

struct Keycap: View {
  let text: String
  var isWide = false

  var body: some View {
    Text(text)
      .font(.system(size: isWide ? 9 : 11, weight: .medium))
      .foregroundStyle(.white.opacity(0.9))
      .padding(.horizontal, isWide ? 0 : 4.5)
      .padding(.leading, isWide ? 3 : 0)
      .padding(.top, isWide ? 1.5 : 0)
      .frame(minWidth: isWide ? 30 : 18, alignment: isWide ? .leading : .center)
      .frame(height: 18)
      .background(.white.opacity(0.16), in: RoundedRectangle(cornerRadius: 3.5, style: .continuous))
  }
}

/// SwiftUI notices the pointer only in the active window, and these windows never are.
struct Pointer: NSViewRepresentable {
  let onChange: (Bool) -> Void

  func makeNSView(context: Context) -> Area {
    let view = Area()
    view.onChange = onChange
    return view
  }

  func updateNSView(_ view: Area, context: Context) { view.onChange = onChange }

  final class Area: NSView {
    var onChange: (Bool) -> Void = { _ in }
    private var isInside = false
    private var observers: [NSObjectProtocol] = []

    override func viewDidMoveToWindow() {
      super.viewDidMoveToWindow()
      observers.forEach(NotificationCenter.default.removeObserver)
      observers = [FloatingPanel.didShowOrHide, NSWindow.didMoveNotification].compactMap { name in
        guard let window else { return nil }
        return NotificationCenter.default.addObserver(forName: name, object: window, queue: .main) { [weak self] _ in self?.look() }
      }
      look()
    }

    override func updateTrackingAreas() {
      super.updateTrackingAreas()
      trackingAreas.forEach(removeTrackingArea)
      addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect], owner: self))
      look()
    }

    /// The view can move, appear or disappear under a pointer that rests, and then there is no event.
    private func look() {
      guard let window, (window as? FloatingPanel)?.isShown ?? true else { return change(false) }
      // The window follows the pointer, but a little later
      guard (window as? FloatingPanel)?.isDragged != true else { return }
      // Not CGRect.contains, which leaves out the topmost row, where the pointer usually comes in
      change(isMousePoint(convert(window.mouseLocationOutsideOfEventStream, from: nil), in: bounds))
    }

    deinit { observers.forEach(NotificationCenter.default.removeObserver) }

    override func mouseEntered(with event: NSEvent) { look() }
    /// The word can still come for a place where the view was before
    override func mouseExited(with event: NSEvent) {
      if trackingAreas.contains(where: { $0 === event.trackingArea }), (window as? FloatingPanel)?.isDragged != true { change(false) } else { look() }
    }
    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    private func change(_ inside: Bool) {
      guard inside != isInside else { return }
      isInside = inside
      DispatchQueue.main.async { [onChange] in onChange(inside) }
    }
  }
}

extension View {
  func onPointer(_ onChange: @escaping (Bool) -> Void) -> some View { background(Pointer(onChange: onChange)) }
}

/// A word with its keys. Only the word reacts to the pointer.
struct Action: View {
  let title: String
  var keys: [String] = []
  var color = Color.white
  var strength = 0.55
  var areKeysDim = false
  let action: () -> Void
  @State private var isHovered = false

  var body: some View {
    Button(action: action) {
      HStack(spacing: 4) {
        Text(title)
          .font(.system(size: 13))
          .foregroundStyle(color.opacity(isHovered ? 1 : strength))
          .padding(.trailing, keys.isEmpty ? 0 : 3)
        ForEach(keys, id: \.self) { key in Keycap(text: key, isWide: key == "esc") }
          .opacity(areKeysDim ? 0.4 : 1)
      }
      .padding(.horizontal, 6)
      .frame(height: 36)
      .contentShape(Rectangle())
    }
    .buttonStyle(.plain)
    .fixedSize()
    .onPointer { inside in withAnimation(.easeOut(duration: 0.1)) { isHovered = inside } }
  }
}

/// How much of a long dictation is written down
struct Percent: View {
  let value: Int

  var body: some View {
    Text("\(value)%").monospacedDigit()
      .contentTransition(isMotionReduced ? .identity : .numericText(value: Double(value)))
      .animation(.easeOut(duration: 0.3), value: value)
      .accessibilityLabel("\(value)% is written down")
  }
}

func clock(_ seconds: Double) -> String {
  let all = Int(max(0, seconds))
  let (hours, minutes, rest) = (all / 3600, all / 60 % 60, all % 60)
  return hours > 0 ? String(format: "%d:%02d:%02d", hours, minutes, rest) : String(format: "%d:%02d", minutes, rest)
}

/// Redrawn once a second, and only while the time runs
struct Clock: View {
  @ObservedObject var model: Model
  /// The time of a recording that has ended
  let last: Double?

  var body: some View {
    TimelineView(.periodic(from: model.startedAt, by: model.state.phase == .recording ? 1 : 3600)) { _ in
      Text(clock((last ?? model.elapsed) + 0.01)).monospacedDigit()
    }
  }
}
