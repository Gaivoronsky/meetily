import AppKit
import SwiftUI

struct WaveLook: Equatable {
  let count: Int
  var pitch: CGFloat = 4
  var width: CGFloat = 2
  let tallest: CGFloat
  /// Brightness of a silent and of the tallest bar
  let dim: Float
  let bright: Float
  var isRound = false

  static let classic = WaveLook(count: 98, tallest: 39, dim: 0.34, bright: 0.94)
  static let hovered = WaveLook(count: 14, tallest: 20, dim: 1, bright: 1, isRound: true)
  static let mini = WaveLook(count: 6, tallest: 10, dim: 1, bright: 1, isRound: true)

  var size: CGSize { CGSize(width: CGFloat(count) * pitch - (pitch - width), height: tallest) }
}

enum WaveMode: Equatable { case sound, processing }

/// Bars that take the shape of the last moment of sound. Every bar is a layer that Core Animation moves. Each step of them
/// is a new picture of the window over its glass, for hours, so there are only as many as the eye needs.
final class WaveView: NSView {
  /// Pictures a second. A display takes a rate that divides its own, and that is not always 30.
  private static let rate = CAFrameRateRange(minimum: 24, maximum: 30, preferred: 30)
  /// The peaks come about every 100 ms, and the bars need the same time to the new shape.
  private static let interval = 0.1

  private let look: WaveLook
  private let bars: [CALayer]
  private var listening: UUID?
  private weak var sound: Sound?
  private var mode = WaveMode.sound
  private var isFlat = false
  /// Its window is on the screen, or it does nothing
  private var isSeen = false
  private var observer: NSObjectProtocol?

  init(look: WaveLook, sound: Sound) {
    self.look = look
    self.sound = sound
    bars = (0..<look.count).map { _ in CALayer() }
    super.init(frame: CGRect(origin: .zero, size: look.size))
    wantsLayer = true
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    for (index, bar) in bars.enumerated() {
      bar.backgroundColor = .white
      bar.bounds.size = CGSize(width: look.width, height: look.width)
      bar.position = CGPoint(x: CGFloat(index) * look.pitch + look.width / 2, y: look.tallest / 2)
      bar.cornerRadius = look.isRound ? look.width / 2 : 0
      bar.opacity = look.dim
      layer?.addSublayer(bar)
    }
    CATransaction.commit()
  }

  required init?(coder: NSCoder) { fatalError("not used") }

  deinit {
    sound?.forget(listening)
    observer.map(NotificationCenter.default.removeObserver)
  }

  override var intrinsicContentSize: NSSize { look.size }

  func setMode(_ next: WaveMode) {
    guard next != mode else { return }
    mode = next
    guard isSeen else { return }
    if next == .processing { startProcessing() } else {
      bars.forEach { $0.removeAllAnimations() }
      show([])
    }
  }

  override func viewDidMoveToWindow() {
    super.viewDidMoveToWindow()
    observer.map(NotificationCenter.default.removeObserver)
    observer = window.map {
      NotificationCenter.default.addObserver(forName: FloatingPanel.didShowOrHide, object: $0, queue: nil) { [weak self] _ in self?.lookAtWindow() }
    }
    lookAtWindow()
  }

  /// The view stays in its window when that goes, for the next recording.
  private func lookAtWindow() {
    let isSeenNow = window?.isVisible == true
    guard isSeenNow != isSeen else { return }
    isSeen = isSeenNow
    if isSeen {
      listening = sound?.listen { [weak self] in self?.show($0) }
      if mode == .processing { startProcessing() }
    } else {
      sound?.forget(listening)
      bars.forEach { $0.removeAllAnimations() }
    }
  }

  private func show(_ peaks: [Float]) {
    guard mode == .sound else { return }
    let isSilent = !peaks.contains { $0 > 0.01 }
    if isSilent && isFlat { return }
    isFlat = isSilent
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    for (index, bar) in bars.enumerated() {
      move(bar, to: isSilent ? 0 : level(peaks, index) * Self.taper(index, look.count), .linear)
    }
    CATransaction.commit()
  }

  private func height(_ level: CGFloat) -> CGFloat { max(look.width, level * look.tallest) }
  private func opacity(_ level: CGFloat) -> Float { look.dim + (look.bright - look.dim) * Float(level) }

  /// As Core Animation does it by itself with a new value, but at the rate above
  private func move(_ bar: CALayer, to level: CGFloat, _ curve: CAMediaTimingFunctionName) {
    let shown = bar.presentation() ?? bar
    let steps: [(String, Double, Double)] = [
      ("bounds.size.height", shown.bounds.height, height(level)), ("opacity", Double(shown.opacity), Double(opacity(level))),
    ]
    for (path, from, to) in steps {
      bar.setValue(to, forKeyPath: path)
      guard from != to else { continue }
      let animation = CABasicAnimation(keyPath: path)
      animation.fromValue = from
      animation.duration = Self.interval
      animation.timingFunction = CAMediaTimingFunction(name: curve)
      animation.preferredFrameRateRange = Self.rate
      bar.add(animation, forKey: path)
    }
  }

  /// The loudest of the peaks that belong to a bar
  private func level(_ peaks: [Float], _ index: Int) -> CGFloat {
    let from = index * peaks.count / look.count
    let to = max(from + 1, (index + 1) * peaks.count / look.count)
    return CGFloat(min(1, peaks[from..<min(to, peaks.count)].max() ?? 0))
  }

  /// The wave runs out at both ends
  static func taper(_ index: Int, _ count: Int) -> CGFloat {
    let ends = min(8, CGFloat(count) / 4)
    let distance = CGFloat(min(index, count - 1 - index))
    return min(1, (distance + 0.3) / ends)
  }

  /// Two crests that travel to the left while the last words are transcribed
  private func startProcessing() {
    isFlat = false
    let period = 0.71, steps = 24
    let start = CACurrentMediaTime() + Self.interval
    for (index, bar) in bars.enumerated() {
      let x = Double(index) / Double(max(1, look.count - 1))
      let crests = look.count > 50 ? Double(look.count) / 39 : 1
      let envelope = pow(sin(.pi * min(max(x, 0.02), 0.98)), 1.2)
      let levels = (0...steps).map { step -> CGFloat in
        let phase = 2 * Double.pi * (x * crests + Double(step) / Double(steps))
        return CGFloat(envelope * (0.25 + 0.75 * pow(0.5 + 0.5 * cos(phase), 1.3)))
      }
      CATransaction.begin()
      CATransaction.setDisableActions(true)
      move(bar, to: levels[0], .default)
      CATransaction.commit()
      let heights = CAKeyframeAnimation(keyPath: "bounds.size.height")
      heights.values = levels.map { height($0) }
      let brightness = CAKeyframeAnimation(keyPath: "opacity")
      brightness.values = levels.map { opacity($0) }
      for (key, animation) in [("height", heights), ("brightness", brightness)] {
        animation.duration = period
        animation.preferredFrameRateRange = Self.rate
        animation.repeatCount = .infinity
        animation.beginTime = bar.convertTime(start, from: nil)
        bar.add(animation, forKey: key)
      }
    }
  }
}

struct Wave: NSViewRepresentable {
  let look: WaveLook
  let sound: Sound
  var mode = WaveMode.sound

  func makeNSView(context: Context) -> WaveView { WaveView(look: look, sound: sound) }
  func updateNSView(_ view: WaveView, context: Context) { view.setMode(mode) }
  func sizeThatFits(_ proposal: ProposedViewSize, nsView: WaveView, context: Context) -> CGSize? { look.size }
}
