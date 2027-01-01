import AppKit
import Combine

enum Style: String, Decodable { case classic, mini, none }

enum Phase: String, Decodable {
  case idle, starting, recording, paused, processing, failed

  var isRunning: Bool { self == .recording || self == .paused }
}

struct Template: Decodable, Equatable, Identifiable {
  let id: String
  let name: String
}

/// The center of a window as a part of the visible area of its screen, from the lower left corner.
struct Place: Decodable, Equatable {
  let x: Double
  let y: Double
}

enum Kind: String, Decodable { case meeting, dictation }

/// What the language model gets besides the words of a dictation
enum Captured: String, Decodable {
  case selected, copied

  var icon: String { self == .selected ? "text.cursor" : "doc.on.clipboard" }
  var name: String { self == .selected ? "The language model gets the selected text" : "The language model gets the copied text" }
}

struct WindowState: Decodable, Equatable {
  /// A dictation has modes where a meeting has templates
  var kind = Kind.meeting
  /// Instead of the usual title of a failure
  var title: String?
  var style = Style.classic
  var keepOnScreen = false
  /// The main window is in front and shows the same meeting
  var makesRoom = false
  var liveText = false
  var phase = Phase.idle
  /// Why a recording failed or has no sound, or what is being processed
  var message: String?
  /// `message` is the text of a dictation, and nothing has failed
  var isText = false
  /// There is no model to transcribe with, and a button leads to them
  var offersModels = false
  /// Another button downloads the usual one, with so many MB
  var downloadMb: Int?
  /// The recording was made, but its meeting could not be saved
  var savingFailed = false
  /// Seconds without pauses
  var elapsed = 0.0
  /// The devices still open after a pause, and nothing is counted yet
  var timeStands = false
  var micSilent = false
  var shortcut: String?
  /// Ends a dictation without a text, in every program
  var cancelShortcut: String?
  /// Of meetings, also while a dictation is shown
  var meetingShortcut: String?
  /// Counts the meetings, so that the closed window of one does not hide the next
  var meeting = 0
  var templates: [Template] = []
  var template = ""
  /// Of dictation, while nothing is recorded: the large window offers both then
  var modes: [Template] = []
  var mode = ""
  var dictationShortcut: String?
  /// The list is open, and this one is marked, because the keys for the next one are held
  var choosing: String?
  /// The list is open, because the user has asked for it at the pill
  var isListOpen = false
  /// The program or the site where a dictation began, if its mode looks at it
  var place: String?
  var captured: [Captured] = []
  /// How much of a long dictation is written down, in percent
  var progress: Int?
  var classicPosition: Place?
  var miniPosition: Place?

  /// Rust has opened the list, and only Rust closes it
  var isListFromRust: Bool { choosing != nil || isListOpen }
  /// A dictation that could not do all, or not at all, has something to say
  var isNotice: Bool { kind == .dictation && phase == .failed && !isText && !isListFromRust }
}

final class Model: ObservableObject {
  @Published var state = WindowState()
  @Published var text = ""
  /// The pointer is over one of the windows
  @Published private(set) var isPointerInside = false
  private var windowsWithPointer: Set<Style> = []
  /// "Discard this recording?"
  @Published var isAskingToDiscard = false
  @Published var isChoosingTemplate = false
  /// Without a recording there are two lists. This one is open, or will be.
  @Published private(set) var listsModes = false
  /// In the list that a click has opened, by the arrow keys
  @Published var markedTemplate: String?
  /// When the time began to count, for a redraw at every full second
  @Published private(set) var startedAt = Date()
  /// The same as a time that stands still while the Mac sleeps, as the time of the recording does
  private var startedUptime = 0.0
  private var phaseSince = 0.0
  private var uptime: Double { ProcessInfo.processInfo.systemUptime }

  let sound = Sound()
  var onEvent: (String) -> Void = { _ in }

  /// Up to here a cancelled recording is discarded without a question
  static let cheapSeconds = 30.0

  /// The lines of the list, and the one that is chosen
  var list: [Template] { listsModes ? state.modes : state.templates }
  var chosen: String { listsModes ? state.mode : state.template }

  var isCounting: Bool { state.phase == .recording && !state.timeStands }
  var elapsed: Double { isCounting ? uptime - startedUptime : state.elapsed }
  var isRunning: Bool { state.phase.isRunning }
  /// As long as the big window has nothing to ask or to tell. ClassicView shows its button then.
  var canShrink: Bool { !isChoosingTemplate && !isAskingToDiscard && state.phase != .failed && state.phase != .idle }

  func apply(_ next: WindowState) {
    startedAt = Date().addingTimeInterval(-next.elapsed)
    startedUptime = uptime - next.elapsed
    let isNewPhase = next.phase != state.phase
    let hadList = state.isListFromRust
    if next.kind != state.kind {
      // The question was about the other one
      isAskingToDiscard = false
      isChoosingTemplate = false
    }
    if isNewPhase { phaseSince = uptime }
    if next.phase != .idle && listsModes {
      listsModes = false
      isChoosingTemplate = false
    }
    state = next
    if !isRunning { isAskingToDiscard = false }
    if isNewPhase && (next.phase == .processing || next.phase == .failed) { isChoosingTemplate = false }
    if next.isListFromRust { isChoosingTemplate = true } else if hadList { isChoosingTemplate = false }
    if next.phase != .recording { sound.show([]) }
  }

  /// Both windows can be on the screen for a moment
  func setPointer(_ isInside: Bool, in window: Style) {
    if isInside { windowsWithPointer.insert(window) } else { windowsWithPointer.remove(window) }
    let now = !windowsWithPointer.isEmpty
    if now != isPointerInside { isPointerInside = now }
  }

  func send(_ type: String, _ values: [String: Any] = [:]) {
    let event = values.merging(["type": type, "kind": state.kind.rawValue]) { $1 }
    guard let json = try? JSONSerialization.data(withJSONObject: event) else { return }
    onEvent(String(decoding: json, as: UTF8.self))
  }

  /// The button and Esc
  func cancel() {
    if isAskingToDiscard {
      isAskingToDiscard = false
    } else if state.isListFromRust {
      // The list goes when Rust says so: until then the window has nothing else to show
      send("stopChoosing")
    } else if isChoosingTemplate {
      isChoosingTemplate = false
    } else if isRunning && elapsed >= Self.cheapSeconds {
      isAskingToDiscard = true
    } else if isRunning || state.phase == .starting {
      send("cancel")
    } else {
      send("dismiss")
    }
  }

  /// The question stays until the recording has gone, see `apply`
  func discard() { send("cancel") }

  func toggle() {
    // The shortcut belongs to the meeting behind the dictation, and only Rust knows how that is
    if state.kind == .dictation { return send("toggleMeeting") }
    switch state.phase {
    case .idle, .failed: send("start")
    case .recording, .paused: send("stop")
    // The next recording waits until this one is saved. A second press right after the stop is an accident.
    case .processing: if uptime - phaseSince > 1 { send("start") }
    case .starting: break
    }
  }

  func openList(ofModes: Bool = false) {
    listsModes = ofModes && state.phase == .idle
    isChoosingTemplate = true
  }

  /// Arrow keys in the open list
  func mark(_ step: Int) {
    guard !list.isEmpty else { return }
    let current = list.firstIndex { $0.id == markedTemplate ?? chosen } ?? -1
    let count = list.count
    markedTemplate = list[((current + step) % count + count) % count].id
  }

  /// Return, or the number of a line
  func chooseMarked(_ number: Int? = nil) {
    let template = number.map { $0 < list.count ? list[$0] : nil } ?? list.first { $0.id == markedTemplate }
    if let template { choose(template) } else if number == nil { cancel() }
  }

  func choose(_ template: Template) {
    if listsModes {
      state.mode = template.id
      isChoosingTemplate = false
      return send("mode", ["value": template.id])
    }
    if !state.isListFromRust {
      state.template = template.id
      isChoosingTemplate = false
    }
    send("template", ["value": template.id])
  }
}

/// Hands the peaks to the waves without redrawing anything else.
final class Sound {
  private var listeners: [UUID: ([Float]) -> Void] = [:]
  private(set) var last: [Float] = []

  func show(_ peaks: [Float]) {
    last = peaks
    listeners.values.forEach { $0(peaks) }
  }

  func listen(_ listener: @escaping ([Float]) -> Void) -> UUID {
    let id = UUID()
    listeners[id] = listener
    listener(last)
    return id
  }

  func forget(_ id: UUID?) {
    if let id { listeners[id] = nil }
  }
}
