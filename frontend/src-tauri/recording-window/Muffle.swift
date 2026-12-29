// The sound of all other programs as from behind a door: Meetily takes it before it is heard, filters it and
// plays it itself. Needs the permission for the audio of the system, which recordings of meetings need too.
import AVFoundation
import CoreAudio
import Foundation

/// Two poles that let only low notes through. The cutoff glides, so that nothing jumps.
struct LowPass {
  private var b0 = 0.0, b1 = 0.0, b2 = 0.0, a1 = 0.0, a2 = 0.0
  /// The last values of each channel
  private var memory: [(Double, Double)]

  init(channels: Int) { memory = Array(repeating: (0, 0), count: channels) }

  mutating func tune(cutoff: Double, rate: Double) {
    let angle = 2 * Double.pi * min(cutoff, rate * 0.45) / rate
    let alpha = sin(angle) / (2 * 0.7071), scale = 1 + alpha
    b1 = (1 - cos(angle)) / scale
    b0 = b1 / 2
    b2 = b0
    a1 = -2 * cos(angle) / scale
    a2 = (1 - alpha) / scale
  }

  mutating func next(_ value: Float, channel: Int) -> Float {
    let input = Double(value), (first, second) = memory[channel]
    let output = b0 * input + first
    memory[channel] = (b1 * input - a1 * output + second, b2 * input - a2 * output)
    return Float(output)
  }
}

final class Muffle {
  static let shared = Muffle()

  private static let open = 18_000.0, closed = 650.0
  /// Seconds from one to the other
  private static let glide = 0.3
  /// Samples with the same cutoff
  private static let piece = 8

  private var tap = AudioObjectID(kAudioObjectUnknown)
  private var device = AudioObjectID(kAudioObjectUnknown)
  private var ioProc: AudioDeviceIOProcID?
  private var next: DispatchWorkItem?
  /// Whether there is any sound at all
  private var check: DispatchWorkItem?
  private var unfollow: [() -> Void] = []
  private let queue = DispatchQueue(label: "Muffle", qos: .userInteractive)

  // Only on `queue`
  private var filter = LowPass(channels: 2)
  private var cutoff = Muffle.open
  private var goal = Muffle.closed
  private var hasHeard = false

  func begin(after delay: Double) {
    next?.cancel()
    let work = DispatchWorkItem { [weak self] in self?.begin() }
    next = work
    DispatchQueue.main.asyncAfter(deadline: .now() + delay, execute: work)
  }

  private func begin() {
    // The last one is still on its way out
    if ioProc != nil { return queue.async { self.goal = Self.closed } }
    // Without sound there is nothing to do, and macOS shows a sign while somebody listens
    guard !Media.players().isEmpty else { return }
    guard start() else {
      end()
      return OtherSound.shared.lower(to: 0.3, after: 0)
    }
    // Without the permission macOS gives only silence, and then the Mac would be mute
    let look = DispatchWorkItem { [weak self] in
      guard let self, self.ioProc != nil, !self.queue.sync(execute: { self.hasHeard }) else { return }
      self.end()
      if !Media.players().isEmpty { OtherSound.shared.lower(to: 0.3, after: 0) }
    }
    check = look
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.6, execute: look)
  }

  /// Other headphones, or another rate: the tap silences the programs there too, but this plays on the old ones.
  private func follow(_ output: AudioObjectID) {
    let changed: AudioObjectPropertyListenerBlock = { [weak self] _, _ in
      DispatchQueue.main.async {
        guard let self, self.ioProc != nil else { return }
        self.end()
        self.begin(after: 0.2)
      }
    }
    for (object, selector) in [
      (AudioObjectID(kAudioObjectSystemObject), kAudioHardwarePropertyDefaultOutputDevice), (output, kAudioDevicePropertyNominalSampleRate),
    ] {
      var address = AudioObjectPropertyAddress(
        mSelector: selector, mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
      if AudioObjectAddPropertyListenerBlock(object, &address, .main, changed) == noErr {
        unfollow.append { AudioObjectRemovePropertyListenerBlock(object, &address, .main, changed) }
      }
    }
  }

  /// Opens the filter again, and then lets go of the sound.
  func finish() {
    next?.cancel()
    check?.cancel()
    guard ioProc != nil else { return }
    queue.async { self.goal = Self.open }
    let work = DispatchWorkItem { [weak self] in self?.end() }
    next = work
    DispatchQueue.main.asyncAfter(deadline: .now() + Self.glide + 0.05, execute: work)
  }

  func end() {
    next?.cancel()
    check?.cancel()
    unfollow.forEach { $0() }
    unfollow = []
    if let ioProc {
      AudioDeviceStop(device, ioProc)
      AudioDeviceDestroyIOProcID(device, ioProc)
    }
    ioProc = nil
    if device != kAudioObjectUnknown { AudioHardwareDestroyAggregateDevice(device) }
    if tap != kAudioObjectUnknown { AudioHardwareDestroyProcessTap(tap) }
    device = AudioObjectID(kAudioObjectUnknown)
    tap = AudioObjectID(kAudioObjectUnknown)
  }

  private func start() -> Bool {
    guard let output = OtherSound.output(), let outputName = OtherSound.name(output), let own = Self.ownProcess() else { return false }
    // The program behind it plays what Meetily plays there, and Meetily would take that again, round and round
    if OtherSound.isVirtual(output) { return false }
    // Everything except Meetily, which would hear itself. The programs are silent while this runs.
    let description = CATapDescription(stereoGlobalTapButExcludeProcesses: [own])
    description.name = "Meetily"
    description.isPrivate = true
    description.muteBehavior = .mutedWhenTapped
    guard AudioHardwareCreateProcessTap(description, &tap) == noErr else { return false }
    let parts: [String: Any] = [
      kAudioAggregateDeviceNameKey: "Meetily Muffle",
      kAudioAggregateDeviceUIDKey: UUID().uuidString,
      kAudioAggregateDeviceMainSubDeviceKey: outputName,
      kAudioAggregateDeviceIsPrivateKey: true,
      kAudioAggregateDeviceIsStackedKey: false,
      kAudioAggregateDeviceTapAutoStartKey: true,
      kAudioAggregateDeviceSubDeviceListKey: [[kAudioSubDeviceUIDKey: outputName]],
      kAudioAggregateDeviceTapListKey: [[kAudioSubTapUIDKey: description.uuid.uuidString, kAudioSubTapDriftCompensationKey: true]],
    ]
    guard AudioHardwareCreateAggregateDevice(parts as CFDictionary, &device) == noErr else { return false }
    let rate = Self.rate(device) ?? 48_000
    queue.sync {
      filter = LowPass(channels: 2)
      cutoff = Self.open
      goal = Self.closed
      hasHeard = false
    }
    let status = AudioDeviceCreateIOProcIDWithBlock(&ioProc, device, queue) { [weak self] _, input, _, output, _ in
      self?.play(input, output, rate)
    }
    guard status == noErr, AudioDeviceStart(device, ioProc) == noErr else { return false }
    follow(output)
    return true
  }

  /// Runs for every few milliseconds of sound.
  private func play(_ input: UnsafePointer<AudioBufferList>, _ output: UnsafeMutablePointer<AudioBufferList>, _ rate: Double) {
    let outputs = UnsafeMutableAudioBufferListPointer(output)
    for buffer in outputs { memset(buffer.mData, 0, Int(buffer.mDataByteSize)) }
    // A headset can have a microphone, which comes first. The tap is the last one.
    guard let source = UnsafeMutableAudioBufferListPointer(UnsafeMutablePointer(mutating: input)).last,
      let samples = source.mData?.assumingMemoryBound(to: Float.self), source.mNumberChannels > 0
    else { return }
    let channels = Int(source.mNumberChannels), frames = Int(source.mDataByteSize) / (4 * channels)
    for frame in 0..<frames {
      if frame % Self.piece == 0 && (cutoff != goal || frame == 0) { glide(rate) }
      let left = samples[frame * channels], right = samples[frame * channels + min(1, channels - 1)]
      if left != 0 || right != 0 { hasHeard = true }
      let sides = (filter.next(left, channel: 0), filter.next(right, channel: 1))
      Self.write(sides, frame, outputs)
    }
  }

  /// The same part of an octave every time, in small pieces: larger ones click.
  private func glide(_ rate: Double) {
    let step = pow(Self.closed / Self.open, Double(Self.piece) / rate / Self.glide)
    cutoff = goal < cutoff ? max(goal, cutoff * step) : min(goal, cutoff / step)
    filter.tune(cutoff: cutoff, rate: rate)
  }

  /// The first two channels, whether they lie in one buffer or in two
  private static func write(_ sides: (Float, Float), _ frame: Int, _ outputs: UnsafeMutableAudioBufferListPointer) {
    var channel = 0
    for buffer in outputs {
      let count = Int(buffer.mNumberChannels)
      guard let samples = buffer.mData?.assumingMemoryBound(to: Float.self), frame < Int(buffer.mDataByteSize) / (4 * max(1, count)) else { continue }
      for own in 0..<count {
        if channel < 2 { samples[frame * count + own] = channel == 0 ? sides.0 : sides.1 }
        channel += 1
      }
    }
  }

  private static func ownProcess() -> AudioObjectID? {
    var address = AudioObjectPropertyAddress(
      mSelector: kAudioHardwarePropertyTranslatePIDToProcessObject, mScope: kAudioObjectPropertyScopeGlobal,
      mElement: kAudioObjectPropertyElementMain)
    var pid = getpid(), process = AudioObjectID(kAudioObjectUnknown), size = UInt32(MemoryLayout<AudioObjectID>.size)
    let status = AudioObjectGetPropertyData(
      AudioObjectID(kAudioObjectSystemObject), &address, UInt32(MemoryLayout<pid_t>.size), &pid, &size, &process)
    return status == noErr && process != kAudioObjectUnknown ? process : nil
  }

  private static func rate(_ device: AudioObjectID) -> Double? {
    var address = AudioObjectPropertyAddress(
      mSelector: kAudioDevicePropertyNominalSampleRate, mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
    var rate = 0.0, size = UInt32(MemoryLayout<Double>.size)
    return AudioObjectGetPropertyData(device, &address, 0, nil, &size, &rate) == noErr && rate > 0 ? rate : nil
  }
}

/// Muffle what the other programs play after `delay` seconds, or let it be heard again
@_cdecl("dictation_muffle")
public func dictationMuffle(_ isOn: Bool, _ delay: Double) {
  DispatchQueue.main.async { if isOn { Muffle.shared.begin(after: delay) } else { Muffle.shared.finish() } }
}
