// The functions that Rust calls. See src/recording_window/macos.rs.
import AppKit

public typealias OnEvent = @convention(c) (UnsafePointer<CChar>) -> Void

@_cdecl("recording_window_start")
public func recordingWindowStart(_ onEvent: @escaping OnEvent) {
  DispatchQueue.main.async {
    Controller.shared.model.onEvent = { json in json.withCString(onEvent) }
  }
}

/// The whole state as JSON. Nothing is shown before the first one.
@_cdecl("recording_window_update")
public func recordingWindowUpdate(_ json: UnsafePointer<CChar>) {
  let data = Data(bytes: json, count: strlen(json))
  DispatchQueue.main.async {
    do {
      Controller.shared.apply(try JSONDecoder().decode(WindowState.self, from: data))
    } catch {
      NSLog("Recording window: unreadable state: %@", String(describing: error))
    }
  }
}

/// Peaks of the last moment of sound, 0 to 1, about ten times a second.
@_cdecl("recording_window_levels")
public func recordingWindowLevels(_ peaks: UnsafePointer<Float>, _ count: Int32) {
  let values = Array(UnsafeBufferPointer(start: peaks, count: Int(count)))
  DispatchQueue.main.async { Controller.shared.model.sound.show(values) }
}

/// "Reduce motion", for what Rust draws
@_cdecl("recording_window_is_motion_reduced")
public func recordingWindowIsMotionReduced() -> Bool { isMotionReduced }

/// The last phrases of the live transcript, or of the answer of a language model.
@_cdecl("recording_window_text")
public func recordingWindowText(_ text: UnsafePointer<CChar>) {
  let phrases = String(cString: text)
  DispatchQueue.main.async { Controller.shared.model.text = phrases }
}
