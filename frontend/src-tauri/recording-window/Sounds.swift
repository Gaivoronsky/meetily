// Short sounds at the start and the end of a dictation, made here, and the volume of everything else.
import AppKit
import AudioToolbox
import CoreAudio

enum Effects {
  /// As Rust numbers them
  enum Kind: Int32 {
    case start = 0, end = 1
    /// No text comes, because nothing was heard
    case empty = 2
  }

  private static var playing: NSSound?

  /// `style` is "soft", "classic" or "mechanical".
  static func play(style: String, kind: Kind, volume: Float) {
    let sound = NSSound(data: wav(samples(style, kind)))
    sound?.volume = volume
    sound?.play()
    playing = sound
  }

  private static let rate = 44_100.0

  private static func samples(_ style: String, _ kind: Kind) -> [Float] {
    switch style {
    case "classic":
      // A small bell: the overtones die sooner. For nothing it is low, and somebody holds it.
      let pitch = kind == .start ? 880.0 : kind == .end ? 587.3 : 392.0
      let held = kind == .empty ? 2.5 : 1
      return render(0.32) { t in
        0.5 * sin(2 * .pi * pitch * t) * exp(-t * 14 * held) + 0.22 * sin(2 * .pi * pitch * 2.76 * t) * exp(-t * 26 * held)
          + 0.1 * sin(2 * .pi * pitch * 5.4 * t) * exp(-t * 45 * held)
      }
    case "mechanical":
      // A key goes down and up. The same noise every time. For nothing it is dull and stays down.
      var seed: UInt32 = 7
      let gap = kind == .start ? 0.045 : kind == .end ? 0.03 : .infinity
      let pitch = kind == .start ? 210.0 : kind == .end ? 160 : 95
      return render(0.12) { t in
        seed = seed &* 1_664_525 &+ 1_013_904_223
        let noise = Double(seed) / Double(UInt32.max) * 2 - 1
        let down = exp(-t * 240), up = t > gap ? 0.55 * exp(-(t - gap) * 320) : 0
        return (noise * 0.5 + 0.5 * sin(2 * .pi * pitch * t)) * (down + up)
      }
    default:
      // A low knock with a trace of a tone, higher at the start than at the end. For nothing two dull ones. It is heard dozens of
      // times a day and only has to say that Tandem listens: so it is quiet and has no hard beginning.
      let (body, tone, knocks) = kind == .start ? (131.0, 392.0, [0.0]) : kind == .end ? (110.0, 293.7, [0.0]) : (98.0, 0.0, [0.0, 0.13])
      return render(0.34) { t in
        knocks.reduce(0.0) { sum, begin in
          let own = t - begin
          guard own > 0 else { return sum }
          let rise = 0.5 - 0.5 * cos(.pi * min(1, own / 0.014))
          return sum + 0.085 * rise * (sin(2 * .pi * body * own) * exp(-own * 32) + 0.4 * sin(2 * .pi * tone * own) * exp(-own * 15))
        }
      }
    }
  }

  private static func render(_ seconds: Double, _ value: (Double) -> Double) -> [Float] {
    let count = Int(seconds * rate)
    return (0..<count).map { index in
      // Neither end may click
      let fade = min(1, Double(index) / 60, Double(count - index) / 600)
      return Float(value(Double(index) / rate) * fade)
    }
  }

  private static func wav(_ samples: [Float]) -> Data {
    var data = Data()
    func add(_ value: some FixedWidthInteger) { withUnsafeBytes(of: value.littleEndian) { data.append(contentsOf: $0) } }
    let size = UInt32(samples.count * 2)
    data.append(contentsOf: "RIFF".utf8); add(36 + size); data.append(contentsOf: "WAVEfmt ".utf8)
    add(UInt32(16)); add(UInt16(1)); add(UInt16(1)); add(UInt32(rate)); add(UInt32(rate) * 2); add(UInt16(2)); add(UInt16(16))
    data.append(contentsOf: "data".utf8); add(size)
    for sample in samples { add(Int16(max(-1, min(1, sample)) * 32_000)) }
    return data
  }
}

/// The volume of the computer during a dictation. Everything is put back as it was.
final class OtherSound {
  static let shared = OtherSound()

  private struct Level: Codable {
    let before: Float
    let now: Float
  }
  private struct Fade {
    let device: String
    let isUp: Bool
    let timer: Timer
  }
  private static let key = "dictationVolumes"

  /// The way back is shorter, because the end sound waits for it
  private static func fadeSeconds(isUp: Bool) -> Double { isUp ? 0.15 : 0.25 }

  private var next: DispatchWorkItem?
  private var fade: Fade?
  /// Seconds until the volume is back
  var rest: Double { fade?.isUp == true ? Self.fadeSeconds(isUp: true) : 0 }

  /// By device, until its volume is back. Also on disk, for a crash and for headphones that were taken off.
  private var levels: [String: Level] {
    get { UserDefaults.standard.data(forKey: Self.key).flatMap { try? JSONDecoder().decode([String: Level].self, from: $0) } ?? [:] }
    set { UserDefaults.standard.set(try? JSONEncoder().encode(newValue), forKey: Self.key) }
  }

  /// To a part of the current volume: 0 is silence
  func lower(to part: Float, after delay: Double) {
    next?.cancel()
    let work = DispatchWorkItem { [weak self] in self?.lower(to: part) }
    next = work
    DispatchQueue.main.asyncAfter(deadline: .now() + delay, execute: work)
  }

  private func lower(to part: Float) {
    restore(isFaded: false)
    guard let device = Self.output(), let name = Self.name(device), let before = Self.volume(device), before > 0 else { return }
    levels[name] = Level(before: before, now: before * part)
    slide(device, name, from: before, to: before * part, isUp: false) {}
  }

  func restore(isFaded: Bool = true) {
    next?.cancel()
    for (name, level) in levels {
      // It is on its way
      if isFaded, let fade, fade.device == name, fade.isUp { continue }
      let isFading = fade?.device == name
      if isFading { stopFade() }
      // A device that is not there keeps its entry until it comes back
      guard let device = Self.device(name), let current = Self.volume(device) else { continue }
      if !isFading && abs(current - level.now) > 0.03 {
        // The user has changed the volume meanwhile: it stays
        levels[name] = nil
      } else if isFaded {
        slide(device, name, from: current, to: level.before, isUp: true) { [weak self] in self?.levels[name] = nil }
      } else {
        Self.set(device, level.before)
        levels[name] = nil
      }
    }
  }

  private func stopFade() {
    fade?.timer.invalidate()
    fade = nil
  }

  private func slide(_ device: AudioDeviceID, _ name: String, from start: Float, to end: Float, isUp: Bool, done: @escaping () -> Void) {
    // Only one at a time: another one is finished at once
    if let fade, fade.isUp, let other = Self.device(fade.device), let level = levels[fade.device] {
      Self.set(other, level.before)
      levels[fade.device] = nil
    }
    stopFade()
    let begun = Date()
    let timer = Timer.scheduledTimer(withTimeInterval: 0.02, repeats: true) { [weak self] _ in
      let progress = Float(min(1, Date().timeIntervalSince(begun) / Self.fadeSeconds(isUp: isUp)))
      Self.set(device, start + (end - start) * progress)
      if progress == 1 {
        self?.stopFade()
        done()
      }
    }
    fade = Fade(device: name, isUp: isUp, timer: timer)
  }

  static func device(_ name: String) -> AudioDeviceID? {
    var address = AudioObjectPropertyAddress(
      mSelector: kAudioHardwarePropertyTranslateUIDToDevice, mScope: kAudioObjectPropertyScopeGlobal,
      mElement: kAudioObjectPropertyElementMain)
    var uid = name as CFString
    var device = AudioDeviceID(0), size = UInt32(MemoryLayout<AudioDeviceID>.size)
    let status = withUnsafeMutablePointer(to: &uid) {
      AudioObjectGetPropertyData(
        AudioObjectID(kAudioObjectSystemObject), &address, UInt32(MemoryLayout<CFString>.size), $0, &size, &device)
    }
    return status == noErr && device != 0 ? device : nil
  }

  static func output() -> AudioDeviceID? {
    var address = AudioObjectPropertyAddress(
      mSelector: kAudioHardwarePropertyDefaultOutputDevice, mScope: kAudioObjectPropertyScopeGlobal,
      mElement: kAudioObjectPropertyElementMain)
    var device = AudioDeviceID(0), size = UInt32(MemoryLayout<AudioDeviceID>.size)
    let status = AudioObjectGetPropertyData(AudioObjectID(kAudioObjectSystemObject), &address, 0, nil, &size, &device)
    return status == noErr && device != 0 ? device : nil
  }

  /// The same after a restart, unlike the number of the device
  static func name(_ device: AudioDeviceID) -> String? {
    var address = AudioObjectPropertyAddress(
      mSelector: kAudioDevicePropertyDeviceUID, mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
    var name: Unmanaged<CFString>?
    var size = UInt32(MemoryLayout<Unmanaged<CFString>?>.size)
    return AudioObjectGetPropertyData(device, &address, 0, nil, &size, &name) == noErr ? name?.takeRetainedValue() as String? : nil
  }

  private static var volumeAddress = AudioObjectPropertyAddress(
    mSelector: kAudioHardwareServiceDeviceProperty_VirtualMainVolume, mScope: kAudioDevicePropertyScopeOutput,
    mElement: kAudioObjectPropertyElementMain)

  /// Nil for devices without a volume, such as many displays
  private static func volume(_ device: AudioDeviceID) -> Float? {
    var volume = Float(0), size = UInt32(MemoryLayout<Float>.size)
    return AudioObjectGetPropertyData(device, &volumeAddress, 0, nil, &size, &volume) == noErr ? volume : nil
  }

  /// A program such as an equalizer takes the sound there and plays it on another device
  static func isVirtual(_ device: AudioDeviceID) -> Bool {
    var address = AudioObjectPropertyAddress(
      mSelector: kAudioDevicePropertyTransportType, mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
    var kind = UInt32(0), size = UInt32(MemoryLayout<UInt32>.size)
    return AudioObjectGetPropertyData(device, &address, 0, nil, &size, &kind) == noErr && kind == kAudioDeviceTransportTypeVirtual
  }

  private static func set(_ device: AudioDeviceID, _ volume: Float) {
    var volume = volume
    AudioObjectSetPropertyData(device, &volumeAddress, 0, nil, UInt32(MemoryLayout<Float>.size), &volume)
  }
}

/// Pauses music and videos during a dictation, as the pause key does, and lets them go on.
///
/// macOS does not tell other programs whether something plays. So only when a program makes sound, it is
/// asked to pause, and it goes on only if its sound has ended after that.
final class Media {
  static let shared = Media()

  /// Of MediaRemote, which has no public header
  private enum Command: Int { case play = 0, pause = 1 }
  private static let send: (@convention(c) (Int, CFDictionary?) -> Bool)? = {
    let framework = "/System/Library/PrivateFrameworks/MediaRemote.framework/MediaRemote"
    guard let handle = dlopen(framework, RTLD_NOW), let symbol = dlsym(handle, "MRMediaRemoteSendCommand") else { return nil }
    return unsafeBitCast(symbol, to: (@convention(c) (Int, CFDictionary?) -> Bool).self)
  }()

  /// Processes that made sound before the pause
  private var paused: Set<pid_t> = []
  private var next: DispatchWorkItem?
  /// Whether something plays on
  private var check: DispatchWorkItem?
  /// Seconds that a program has for its pause. Some take longer: then the Mac is mute although nothing plays.
  private static let patience = 1.0

  func pause(after delay: Double) {
    next?.cancel()
    let work = DispatchWorkItem { [weak self] in
      // The last dictation has not let the music go on yet
      guard let self, self.paused.isEmpty else { return }
      let players = Self.players()
      if !players.isEmpty && Self.send?(Command.pause.rawValue, nil) == true { self.paused = players }
    }
    next = work
    DispatchQueue.main.asyncAfter(deadline: .now() + delay, execute: work)
  }

  /// A game knows no pause, only one of two players gets the command, and macOS may not take it. Then the Mac is mute
  /// until the volume comes back with the end of the dictation, but not if somebody is in a call.
  func muteRest(after delay: Double) {
    check?.cancel()
    let work = DispatchWorkItem {
      if !Self.players().isEmpty && !Self.isInCall { OtherSound.shared.lower(to: 0, after: 0) }
    }
    check = work
    DispatchQueue.main.asyncAfter(deadline: .now() + delay + Self.patience, execute: work)
  }

  /// Some players end their sound seconds after a pause, so this looks more than once.
  func resume(looks: Int = 16) {
    next?.cancel()
    check?.cancel()
    guard !paused.isEmpty else { return }
    if !paused.isSubset(of: Self.players()) {
      paused = []
      _ = Self.send?(Command.play.rawValue, nil)
    } else if looks > 0 {
      let work = DispatchWorkItem { [weak self] in self?.resume(looks: looks - 1) }
      next = work
      DispatchQueue.main.asyncAfter(deadline: .now() + 0.5, execute: work)
    } else {
      // A game, for example, which knows no pause
      paused = []
    }
  }

  /// Programs that make sound, without calls: those use the microphone too.
  static func players() -> Set<pid_t> {
    pids(processes().filter { plays($0) && !listens($0) && isProgram($0) })
  }

  private static var isInCall: Bool { !pids(processes().filter { plays($0) && listens($0) }).isEmpty }

  private static func plays(_ process: AudioObjectID) -> Bool { number(process, kAudioProcessPropertyIsRunningOutput) == 1 }
  private static func listens(_ process: AudioObjectID) -> Bool { number(process, kAudioProcessPropertyIsRunningInput) != 0 }

  /// Without Tandem. Its page plays in a process of WebKit, and stops by itself when a dictation begins: here it would be
  /// played again after that.
  private static func pids(_ processes: [AudioObjectID]) -> Set<pid_t> {
    Set(processes.compactMap { number($0, kAudioProcessPropertyPID).map(pid_t.init(bitPattern:)) }).filter { !isOwn($0) }
  }

  /// Which program macOS holds responsible for a process, such as for a part of WebKit. It has no public header.
  private static let responsible: (@convention(c) (pid_t) -> pid_t)? = {
    guard let symbol = dlsym(dlopen(nil, RTLD_NOW), "responsibility_get_pid_responsible_for_pid") else { return nil }
    return unsafeBitCast(symbol, to: (@convention(c) (pid_t) -> pid_t).self)
  }()

  private static func isOwn(_ process: pid_t) -> Bool { process == getpid() || responsible?(process) == getpid() }

  /// Everything that has ever used sound
  private static func processes() -> [AudioObjectID] {
    var address = AudioObjectPropertyAddress(
      mSelector: kAudioHardwarePropertyProcessObjectList, mScope: kAudioObjectPropertyScopeGlobal,
      mElement: kAudioObjectPropertyElementMain)
    let system = AudioObjectID(kAudioObjectSystemObject)
    var size = UInt32(0)
    guard AudioObjectGetPropertyDataSize(system, &address, 0, nil, &size) == noErr else { return [] }
    var processes = [AudioObjectID](repeating: 0, count: Int(size) / MemoryLayout<AudioObjectID>.size)
    guard AudioObjectGetPropertyData(system, &address, 0, nil, &size, &processes) == noErr else { return [] }
    return processes
  }

  /// Not the parts of macOS that play the sound of a notification
  private static func isProgram(_ process: AudioObjectID) -> Bool {
    var address = AudioObjectPropertyAddress(
      mSelector: kAudioProcessPropertyBundleID, mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
    var name: Unmanaged<CFString>?
    var size = UInt32(MemoryLayout<Unmanaged<CFString>?>.size)
    guard AudioObjectGetPropertyData(process, &address, 0, nil, &size, &name) == noErr, let id = name?.takeRetainedValue() as String?
    else { return false }
    return !id.isEmpty && !["com.apple.systemsound", "com.apple.notificationcenter", "com.apple.usernot"].contains { id.lowercased().hasPrefix($0) }
  }

  private static func number(_ process: AudioObjectID, _ selector: AudioObjectPropertySelector) -> UInt32? {
    var address = AudioObjectPropertyAddress(
      mSelector: selector, mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
    var value = UInt32(0), size = UInt32(MemoryLayout<UInt32>.size)
    return AudioObjectGetPropertyData(process, &address, 0, nil, &size, &value) == noErr ? value : nil
  }
}

@_cdecl("dictation_effect")
public func dictationEffect(_ style: UnsafePointer<CChar>, _ kind: Int32, _ volume: Float) {
  guard let kind = Effects.Kind(rawValue: kind) else { return }
  let style = String(cString: style)
  DispatchQueue.main.async {
    // The end would be faint while the volume is still on its way up
    DispatchQueue.main.asyncAfter(deadline: .now() + (kind == .start ? 0 : OtherSound.shared.rest)) {
      Effects.play(style: style, kind: kind, volume: volume)
    }
  }
}

/// The volume of everything else as a part of the current one after `delay` seconds, or below 0 to put it back
@_cdecl("dictation_other_sound")
public func dictationOtherSound(_ part: Float, _ delay: Double) {
  DispatchQueue.main.async {
    if part < 0 { OtherSound.shared.restore() } else { OtherSound.shared.lower(to: part, after: delay) }
  }
}

/// Pause what plays after `delay` seconds, or let it go on
@_cdecl("dictation_pause_media")
public func dictationPauseMedia(_ isPaused: Bool, _ delay: Double) {
  DispatchQueue.main.async { if isPaused { Media.shared.pause(after: delay) } else { Media.shared.resume() } }
}

/// After a pause that begins in `delay` seconds: mute what plays on. `dictation_other_sound` brings the volume back.
@_cdecl("dictation_mute_rest")
public func dictationMuteRest(_ delay: Double) {
  DispatchQueue.main.async { Media.shared.muteRest(after: delay) }
}

/// Before the program ends. Main thread only.
@_cdecl("dictation_restore_sound_now")
public func dictationRestoreSoundNow() {
  OtherSound.shared.restore(isFaded: false)
  InputVolume.shared.restore()
  Media.shared.resume(looks: 0)
  Muffle.shared.end()
}
