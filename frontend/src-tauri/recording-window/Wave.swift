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

/// Bars that take the shape of the last moment of sound. Every bar is a layer: Core Animation moves
/// them, so that an hour of recording costs almost nothing.
final class WaveView: NSView {
  private let look: WaveLook
  private let bars: [CALayer]
  private var listening: UUID?
  private weak var sound: Sound?
  private var mode = WaveMode.sound
  private var isFlat = false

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
    listening = sound.listen { [weak self] in self?.show($0) }
  }

  required init?(coder: NSCoder) { fatalError("not used") }

  deinit { sound?.forget(listening) }

  override var intrinsicContentSize: NSSize { look.size }

  func setMode(_ next: WaveMode) {
    guard next != mode else { return }
    mode = next
    if next == .processing { startProcessing() } else {
      bars.forEach { $0.removeAllAnimations() }
      show([])
    }
  }

  /// The peaks come about every 100 ms, and the bars need the same time to the new shape.
  private func show(_ peaks: [Float]) {
    guard mode == .sound else { return }
    let isSilent = !peaks.contains { $0 > 0.01 }
    if isSilent && isFlat { return }
    isFlat = isSilent
    CATransaction.begin()
    CATransaction.setAnimationDuration(0.1)
    CATransaction.setAnimationTimingFunction(CAMediaTimingFunction(name: .linear))
    for (index, bar) in bars.enumerated() {
      set(bar, isSilent ? 0 : level(peaks, index) * Self.taper(index, look.count))
    }
    CATransaction.commit()
  }

  private func height(_ level: CGFloat) -> CGFloat { max(look.width, level * look.tallest) }
  private func opacity(_ level: CGFloat) -> Float { look.dim + (look.bright - look.dim) * Float(level) }

  private func set(_ bar: CALayer, _ level: CGFloat) {
    bar.bounds.size.height = height(level)
    bar.opacity = opacity(level)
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
    let period = 0.71, morph = 0.1, steps = 24
    let start = CACurrentMediaTime() + morph
    for (index, bar) in bars.enumerated() {
      let x = Double(index) / Double(max(1, look.count - 1))
      let crests = look.count > 50 ? Double(look.count) / 39 : 1
      let envelope = pow(sin(.pi * min(max(x, 0.02), 0.98)), 1.2)
      let levels = (0...steps).map { step -> CGFloat in
        let phase = 2 * Double.pi * (x * crests + Double(step) / Double(steps))
        return CGFloat(envelope * (0.25 + 0.75 * pow(0.5 + 0.5 * cos(phase), 1.3)))
      }
      CATransaction.begin()
      CATransaction.setAnimationDuration(morph)
      set(bar, levels[0])
      CATransaction.commit()
      let heights = CAKeyframeAnimation(keyPath: "bounds.size.height")
      heights.values = levels.map { height($0) }
      let brightness = CAKeyframeAnimation(keyPath: "opacity")
      brightness.values = levels.map { opacity($0) }
      for (key, animation) in [("height", heights), ("brightness", brightness)] {
        animation.duration = period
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
