// What dictation changes at the microphone, and why it may hear nothing.
import AVFoundation
import AppKit
import CoreAudio
import IOKit
import SystemConfiguration

/// The input volume of the system microphone: as loud as it can be during a dictation
final class InputVolume {
  static let shared = InputVolume()
  /// The old volumes by the name of the device and the channel. They survive a crash.
  private static let key = "dictationInputVolumes"
  private var changed: [String: Float] {
    get { UserDefaults.standard.dictionary(forKey: Self.key) as? [String: Float] ?? [:] }
    set { UserDefaults.standard.set(newValue.isEmpty ? nil : newValue, forKey: Self.key) }
  }

  func raise() {
    guard changed.isEmpty, let device = Self.device(), let name = OtherSound.name(device) else { return }
    // Some devices have one volume, others one for each channel
    for element in [kAudioObjectPropertyElementMain, 1, 2] {
      guard let volume = Self.volume(device, element), volume < 1, Self.set(device, element, 1) else { continue }
      changed["\(element) \(name)"] = volume
      if element == kAudioObjectPropertyElementMain { return }
    }
  }

  func restore() {
    var left = changed
    for (key, volume) in left {
      let parts = key.split(separator: " ", maxSplits: 1)
      guard parts.count == 2, let element = UInt32(parts[0]) else { left[key] = nil; continue }
      // A device that is not there now gets its volume back later
      guard let device = OtherSound.device(String(parts[1])) else { continue }
      // Not if the user has changed it meanwhile
      if Self.volume(device, element) == 1 { _ = Self.set(device, element, volume) }
      left[key] = nil
    }
    changed = left
  }

  private static func device() -> AudioDeviceID? {
    var address = AudioObjectPropertyAddress(
      mSelector: kAudioHardwarePropertyDefaultInputDevice, mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
    var device = AudioDeviceID(0), size = UInt32(MemoryLayout<AudioDeviceID>.size)
    let status = AudioObjectGetPropertyData(AudioObjectID(kAudioObjectSystemObject), &address, 0, nil, &size, &device)
    return status == noErr && device != 0 ? device : nil
  }

  private static func address(_ element: UInt32) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress(mSelector: kAudioDevicePropertyVolumeScalar, mScope: kAudioDevicePropertyScopeInput, mElement: element)
  }

  private static func volume(_ device: AudioDeviceID, _ element: UInt32) -> Float? {
    var address = address(element), volume = Float(0), size = UInt32(MemoryLayout<Float>.size)
    guard AudioObjectHasProperty(device, &address) else { return nil }
    return AudioObjectGetPropertyData(device, &address, 0, nil, &size, &volume) == noErr ? volume : nil
  }

  private static func set(_ device: AudioDeviceID, _ element: UInt32, _ volume: Float) -> Bool {
    var address = address(element), volume = volume, isSettable = DarwinBoolean(false)
    guard AudioObjectIsPropertySettable(device, &address, &isSettable) == noErr, isSettable.boolValue else { return false }
    return AudioObjectSetPropertyData(device, &address, 0, nil, UInt32(MemoryLayout<Float>.size), &volume) == noErr
  }
}

@_cdecl("dictation_raise_microphone")
public func dictationRaiseMicrophone(_ isRaised: Bool) {
  DispatchQueue.main.async { if isRaised { InputVolume.shared.raise() } else { InputVolume.shared.restore() } }
}

/// An `AVAuthorizationStatus`. Asks nobody.
@_cdecl("microphone_status")
public func microphoneStatus() -> Int32 { Int32(AVCaptureDevice.authorizationStatus(for: .audio).rawValue) }

/// macOS asks the user, but only once. The answer comes on any thread.
@_cdecl("microphone_ask")
public func microphoneAsk(_ onAnswer: @escaping @convention(c) (Bool) -> Void) {
  AVCaptureDevice.requestAccess(for: .audio) { onAnswer($0) }
}

/// The microphone of a closed MacBook is off.
@_cdecl("dictation_is_lid_closed")
public func dictationIsLidClosed() -> Bool {
  let service = IOServiceGetMatchingService(kIOMainPortDefault, IOServiceMatching("IOPMrootDomain"))
  guard service != 0 else { return false }
  defer { IOObjectRelease(service) }
  let state = IORegistryEntryCreateCFProperty(service, "AppleClamshellState" as CFString, kCFAllocatorDefault, 0)
  return state?.takeRetainedValue() as? Bool ?? false
}

@_cdecl("dictation_user_name")
public func dictationUserName() -> UnsafeMutablePointer<CChar>? { strdup(NSFullUserName()) }

/// As in System Settings > General > Sharing.
/// https://developer.apple.com/documentation/systemconfiguration/scdynamicstorecopycomputername(_:_:)
@_cdecl("dictation_computer_name")
public func dictationComputerName() -> UnsafeMutablePointer<CChar>? {
  (SCDynamicStoreCopyComputerName(nil, nil) as String?).flatMap { strdup($0) }
}
