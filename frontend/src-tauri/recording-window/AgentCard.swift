// A card at the upper right corner: a coding agent has finished, asks or needs a permission, and the user answers here.
// An error that has stopped it, what it asks only in its own window, and all of an agent that takes no answer is only told.
import AppKit
import SwiftUI

struct AgentState: Decodable, Equatable {
  struct Choice: Decodable, Equatable {
    let label: String
    let description: String
  }

  var id = 0
  var agent = "Claude Code"
  /// Which of several questions
  var step = 0
  var kind = ""
  /// Otherwise the card only tells something
  var takesAnswer = true
  var title = ""
  var folder = ""
  /// The bundle identifier of the program with the session
  var program = ""
  /// This session can be silent
  var hasSession = false
  /// The folder where the session was started, or empty
  var project = ""
  var text = ""
  var options: [Choice] = []
  /// More than one option can be chosen
  var many = false
  /// What "Allow this session" allows besides. Without them there is no such button.
  var grants: [String] = []
  /// The rules that "Always in this project" makes. Without them there is no such button.
  var rules: [String] = []
  /// Where they are kept
  var aboutRules = ""
  var more = 0
  var isAnswering = false
  /// Starts an answer by voice
  var shortcut: String?

  /// What the user decides about. Another one needs a new look.
  var subject: String { "\(id)/\(step)" }
}

final class AgentModel: ObservableObject {
  @Published var state = AgentState()
  @Published var isShown = false
  @Published var typed = ""
  @Published var chosen: Set<Int> = []
  /// The end of the text was on the screen
  @Published var hasSeenEnd = false
  var onEvent: (String) -> Void = { _ in }

  /// When the subject came
  private var since = 0.0
  /// Under the pointer when the mouse went down
  private var pressed: String?
  private static let tooNew = 0.8

  func become(_ next: AgentState) {
    let isNew = next.subject != state.subject
    state = next
    guard isNew else { return }
    typed = ""
    chosen = []
    hasSeenEnd = false
    since = ProcessInfo.processInfo.systemUptime
  }

  /// The second click of a double click belongs to what was there before.
  func mouseDown(_ clicks: Int) { pressed = clicks == 1 ? state.subject : nil }

  private var isSettled: Bool { ProcessInfo.processInfo.systemUptime - since >= Self.tooNew }

  /// For a button: only for what the user saw when the mouse went down
  func click(_ type: String, _ values: [String: Any] = [:]) { ifMeant { send(type, values) } }

  private func ifMeant(_ action: () -> Void) {
    defer { pressed = nil }
    // VoiceOver presses without a mouse
    let isMeant = pressed == state.subject || pressed == nil && NSWorkspace.shared.isVoiceOverEnabled
    if isMeant && isSettled { action() }
  }

  /// The one with the session, if it still runs
  var program: NSRunningApplication? { NSRunningApplication.runningApplications(withBundleIdentifier: state.program).first }

  /// The card goes when the program is in front.
  func openProgram() {
    ifMeant {
      // Its own `activate` works only while Meetily is in front
      guard let place = program?.bundleURL else { return }
      NSWorkspace.shared.openApplication(at: place, configuration: NSWorkspace.OpenConfiguration())
    }
  }

  /// What should show no card any more
  func showMenu() {
    let menu = NSMenu()
    if state.hasSession { menu.addItem(MenuItem("No cards from this session") { [weak self] in self?.click("silenceSession") }) }
    if !state.project.isEmpty { menu.addItem(MenuItem("No cards from \(state.project)") { [weak self] in self?.click("silenceProject") }) }
    menu.popUp(positioning: nil, at: NSEvent.mouseLocation, in: nil)
  }

  func submit() {
    let text = typed.trimmingCharacters(in: .whitespacesAndNewlines)
    if !text.isEmpty && isSettled { send("text", ["text": text]) }
  }

  func send(_ type: String, _ values: [String: Any] = [:]) {
    let event = values.merging(["type": type, "id": state.id]) { own, _ in own }
    guard let json = try? JSONSerialization.data(withJSONObject: event) else { return }
    onEvent(String(decoding: json, as: UTF8.self))
  }
}

/// Takes the keyboard only for its text field, and never brings Meetily to the front
final class AgentPanel: NSPanel {
  override var canBecomeKey: Bool { true }
  override var canBecomeMain: Bool { false }
  var onMouseDown: (Int) -> Void = { _ in }

  override func sendEvent(_ event: NSEvent) {
    if event.type == .leftMouseDown { onMouseDown(event.clickCount) }
    super.sendEvent(event)
  }
}

final class AgentCard {
  static let shared = AgentCard()
  static let width = 400.0
  static let margin = 24.0

  let model = AgentModel()
  private var panel: AgentPanel?
  private var hiding: DispatchWorkItem?

  func start() {
    let center = NSWorkspace.shared.notificationCenter
    center.addObserver(forName: NSWorkspace.didActivateApplicationNotification, object: nil, queue: .main) { [weak self] note in
      let app = note.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication
      if let app { self?.tellFront(app.processIdentifier) }
    }
    if let app = NSWorkspace.shared.frontmostApplication { tellFront(app.processIdentifier) }
  }

  private func tellFront(_ pid: pid_t) { model.send("front", ["pid": Int(pid)]) }

  func show(_ state: AgentState?) {
    guard let state else { return hide() }
    hiding?.cancel()
    let isNew = state.subject != model.state.subject
    model.become(state)
    let panel = panel ?? make()
    self.panel = panel
    // What the user is typing was for the last one. Without the window the keyboard goes back to the program in front.
    if isNew && panel.isKeyWindow {
      panel.orderOut(nil)
      panel.orderFrontRegardless()
    }
    if !model.isShown {
      place(panel)
      panel.orderFrontRegardless()
    }
    model.isShown = true
  }

  private func hide() {
    guard model.isShown else { return }
    model.isShown = false
    // After the way out
    let work = DispatchWorkItem { [weak self] in self?.panel?.orderOut(nil) }
    hiding = work
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.35, execute: work)
  }

  private func place(_ panel: NSPanel) {
    let mouse = NSEvent.mouseLocation
    guard let screen = NSScreen.screens.first(where: { NSMouseInRect(mouse, $0.frame, false) }) ?? NSScreen.main else { return }
    let area = screen.visibleFrame
    panel.setFrameOrigin(CGPoint(x: area.maxX - panel.frame.width, y: area.maxY - panel.frame.height))
  }

  private func make() -> AgentPanel {
    // Higher than any card. Clicks go through where nothing is drawn.
    let size = CGSize(width: Self.width + 2 * Self.margin, height: 780)
    let panel = AgentPanel(
      contentRect: CGRect(origin: .zero, size: size), styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
    panel.title = "Coding agent"
    panel.level = .statusBar
    panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary, .ignoresCycle]
    panel.isReleasedWhenClosed = false
    panel.hidesOnDeactivate = false
    panel.allowsToolTipsWhenApplicationIsInactive = true
    panel.canHide = false
    panel.isOpaque = false
    panel.backgroundColor = .clear
    panel.hasShadow = false
    panel.becomesKeyOnlyIfNeeded = true
    panel.onMouseDown = { [weak self] in self?.model.mouseDown($0) }
    panel.animationBehavior = .none
    panel.appearance = NSAppearance(named: .darkAqua)
    panel.contentView = Host(rootView: AgentView(model: model).frame(width: size.width, height: size.height, alignment: .topTrailing))
    return panel
  }
}

struct AgentView: View {
  @ObservedObject var model: AgentModel
  @State private var textHeight = 0.0
  @FocusState private var isTyping: Bool

  private static let radius = 22.0
  private static let mostHeight = 210.0
  private var state: AgentState { model.state }

  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      header.padding(.horizontal, 16).padding(.top, 14)
      if !state.text.isEmpty { text.padding(.top, 8) }
      if !state.options.isEmpty { options.padding(.horizontal, 8).padding(.top, 10) }
      if state.kind == "permission" { permission.padding(.horizontal, 12).padding(.top, 12) }
      if state.takesAnswer { bar.padding(8).padding(.top, 4) } else { place.padding(12) }
    }
    .frame(width: AgentCard.width)
    .background {
      Glass(radius: Self.radius)
      RoundedRectangle(cornerRadius: Self.radius, style: .continuous).fill(.black.opacity(0.6))
    }
    .overlay {
      RoundedRectangle(cornerRadius: Self.radius, style: .continuous).strokeBorder(.white.opacity(0.1))
      RoundedRectangle(cornerRadius: Self.radius + 0.5, style: .continuous).stroke(.black.opacity(0.7), lineWidth: 0.5).padding(-0.5)
    }
    .compositingGroup()
    .shadow(color: .black.opacity(0.35), radius: 14, y: 6)
    .padding(AgentCard.margin)
    // Comes from the edge of the screen, leaves into a blur
    .offset(x: model.isShown || isMotionReduced ? 0 : 36)
    .modifier(Blurred(isHidden: !model.isShown, radius: isMotionReduced ? 0 : 9))
    .animation(model.isShown ? .spring(response: 0.32, dampingFraction: 0.78) : .easeIn(duration: 0.2), value: model.isShown)
    .animation(.spring(response: 0.3, dampingFraction: 0.9), value: state)
    .environment(\.colorScheme, .dark)
  }

  private var header: some View {
    HStack(spacing: 10) {
      Image(systemName: icon)
        .font(.system(size: 17)).foregroundStyle(state.agent == "Claude Code" ? Color(red: 0.85, green: 0.47, blue: 0.34) : .white.opacity(0.85)).frame(width: 22)
        .contentTransition(.opacity)
      VStack(alignment: .leading, spacing: 1) {
        Text(state.title).font(.system(size: 13, weight: .semibold)).foregroundStyle(.white.opacity(0.95))
        HStack(spacing: 4) {
          Text(state.folder).lineLimit(1).truncationMode(.middle).help(state.folder)
          if state.more > 0 { Text("+\(state.more) more").fixedSize() }
        }
        .font(.system(size: 11)).foregroundStyle(.white.opacity(0.6))
      }
      Spacer(minLength: 0)
      HStack(spacing: 0) {
        if state.hasSession || !state.project.isEmpty { HeaderButton(icon: "ellipsis", name: "More") { model.showMenu() } }
        HeaderButton(icon: "xmark", name: "Close") { model.click("close") }
      }
    }
  }

  private var icon: String {
    switch state.kind {
    case "permission": "lock.shield"
    case "question": "questionmark.bubble"
    case "failed": "exclamationmark.triangle"
    case "waits": "exclamationmark.bubble"
    default: "checkmark.circle"
    }
  }

  /// Instead of an answer, which the agent would not take
  @ViewBuilder private var place: some View {
    if let name = model.program?.localizedName { WideButton(title: "Open \(name)") { model.openProgram() } }
  }

  private var text: some View {
    ScrollView {
      Group {
        if state.kind == "permission" {
          Text(state.text).font(.system(size: 12, design: .monospaced))
        } else if state.kind == "failed" || state.kind == "waits" {
          Text(state.text).font(.system(size: 13))
        } else {
          Text(Self.markdown(state.text)).font(.system(size: 13))
        }
      }
      .foregroundStyle(.white.opacity(0.85)).textSelection(.enabled).lineSpacing(2)
      .frame(maxWidth: .infinity, alignment: .leading)
      .padding(.horizontal, 16)
      .background(GeometryReader { space in
        let frame = space.frame(in: .named("text"))
        Color.clear.preference(key: Extent.self, value: Extent.Value(height: frame.height, bottom: frame.maxY))
      })
    }
    .coordinateSpace(name: "text")
    .onPreferenceChange(Extent.self) { extent in
      textHeight = extent.height
      if extent.height > 0 && extent.bottom <= Self.mostHeight + 4 { model.hasSeenEnd = true }
    }
    .frame(height: min(textHeight, Self.mostHeight))
    // More below: the text fades out there
    .mask {
      VStack(spacing: 0) {
        Color.black
        LinearGradient(colors: [.black, .black.opacity(model.hasSeenEnd ? 1 : 0)], startPoint: .top, endPoint: .bottom).frame(height: 28)
      }
    }
    .id(state.subject)
  }

  private static func markdown(_ text: String) -> AttributedString {
    let options = AttributedString.MarkdownParsingOptions(interpretedSyntax: .inlineOnlyPreservingWhitespace)
    return (try? AttributedString(markdown: text, options: options)) ?? AttributedString(text)
  }

  private var options: some View {
    VStack(spacing: 4) {
      ForEach(Array(state.options.enumerated()), id: \.offset) { index, option in
        OptionRow(
          option: option, isFirst: index == 0, isLast: index == state.options.count - 1,
          isChosen: state.many ? model.chosen.contains(index) : nil
        ) {
          if state.many { model.chosen.formSymmetricDifference([index]) } else { model.click("text", ["text": option.label]) }
        }
      }
      if state.many {
        WideButton(title: "Answer") {
          model.click("text", ["text": model.chosen.sorted().map { state.options[$0].label }.joined(separator: ", ")])
        }
        .disabled(model.chosen.isEmpty).opacity(model.chosen.isEmpty ? 0.4 : 1).padding(.top, 4)
      }
    }
  }

  private var permission: some View {
    VStack(alignment: .leading, spacing: 8) {
      if !state.grants.isEmpty {
        Text("“Allow this session” also allows, until it ends: \(state.grants.joined(separator: "; "))")
          .font(.system(size: 11)).foregroundStyle(.white.opacity(0.65)).fixedSize(horizontal: false, vertical: true).padding(.horizontal, 4)
      }
      HStack(spacing: 8) {
        WideButton(title: "Deny") { model.click("deny") }
        Group {
          WideButton(title: "Allow once") { model.click("allow") }
          if !state.grants.isEmpty { WideButton(title: "Allow this session") { model.click("allowForSession") } }
        }
        .modifier(AfterReading(hasSeenEnd: model.hasSeenEnd))
      }
      if !state.rules.isEmpty {
        VStack(alignment: .leading, spacing: 4) {
          Text(state.aboutRules).font(.system(size: 11)).foregroundStyle(.white.opacity(0.65))
          Text(state.rules.joined(separator: "\n")).font(.system(size: 11, design: .monospaced)).foregroundStyle(.white.opacity(0.85))
        }
        .fixedSize(horizontal: false, vertical: true).padding(.horizontal, 4).padding(.top, 2)
        WideButton(title: "Always in this project") { model.click("allowInProject") }.modifier(AfterReading(hasSeenEnd: model.hasSeenEnd))
      }
      if !model.hasSeenEnd {
        Text("Scroll to the end to allow it").font(.system(size: 11)).foregroundStyle(.orange).padding(.horizontal, 4)
      }
    }
  }

  private var prompt: String {
    switch state.kind {
    case "permission": "Or say what to do instead"
    case "question": state.options.isEmpty ? "Your answer" : "Another answer"
    default: "What next?"
    }
  }

  private var keys: [String] { state.shortcut.flatMap(Shortcut.init)?.caps ?? [] }

  private var bar: some View {
    HStack(spacing: 6) {
      if state.isAnswering {
        Image(systemName: "waveform").font(.system(size: 12)).foregroundStyle(.white.opacity(0.7)).padding(.leading, 12)
          .symbolEffect(.variableColor.iterative, options: .repeating, isActive: !isMotionReduced)
        Text("Your dictation goes to \(state.agent)").font(.system(size: 13)).foregroundStyle(.white.opacity(0.7))
        Spacer(minLength: 0)
      } else {
        TextField("", text: $model.typed, prompt: Text(prompt).foregroundStyle(.white.opacity(0.45)), axis: .vertical)
          .textFieldStyle(.plain).font(.system(size: 13)).foregroundStyle(.white.opacity(0.95)).lineLimit(1...5)
          .focused($isTyping).onSubmit { model.submit() }
          .padding(.leading, 12).padding(.vertical, 9)
        if model.typed.isEmpty { ForEach(keys, id: \.self) { Keycap(text: $0).opacity(0.6) } }
        IconButton(icon: model.typed.isEmpty ? "mic.fill" : "arrow.up", name: model.typed.isEmpty ? "Speak" : "Send") {
          if model.typed.isEmpty { model.click("speak") } else { model.submit() }
        }
      }
    }
    .frame(minHeight: 36)
    .background(.black.opacity(0.22), in: RoundedRectangle(cornerRadius: 14, style: .continuous))
    .animation(.easeOut(duration: 0.15), value: state.isAnswering)
  }
}

/// Nobody allows what is hidden below.
private struct AfterReading: ViewModifier {
  let hasSeenEnd: Bool

  func body(content: Content) -> some View { content.disabled(!hasSeenEnd).opacity(hasSeenEnd ? 1 : 0.4) }
}

/// How high the text is, and where it ends in the part that is seen
private struct Extent: PreferenceKey {
  struct Value: Equatable {
    var height = 0.0
    var bottom = 0.0
  }
  static let defaultValue = Value()
  static func reduce(value: inout Value, nextValue: () -> Value) {
    let next = nextValue()
    if next.height > 0 { value = next }
  }
}

private struct OptionRow: View {
  let option: AgentState.Choice
  let isFirst: Bool
  let isLast: Bool
  /// Nil if a click is already the answer
  let isChosen: Bool?
  let action: () -> Void
  @State private var isHovered = false

  var body: some View {
    Button(action: action) {
      HStack(spacing: 10) {
        if let isChosen {
          Image(systemName: isChosen ? "checkmark.circle.fill" : "circle").font(.system(size: 14)).foregroundStyle(.white.opacity(isChosen ? 0.95 : 0.4))
        }
        label
      }
      .frame(maxWidth: .infinity, alignment: .leading)
      .padding(.horizontal, 12).padding(.vertical, 7)
      .background(
        isHovered ? AnyShapeStyle(.white.opacity(0.1)) : AnyShapeStyle(.black.opacity(0.22)),
        in: UnevenRoundedRectangle(
          topLeadingRadius: isFirst ? 14 : 6, bottomLeadingRadius: isLast ? 14 : 6, bottomTrailingRadius: isLast ? 14 : 6,
          topTrailingRadius: isFirst ? 14 : 6, style: .continuous))
      .contentShape(Rectangle())
    }
    .buttonStyle(.plain)
    .accessibilityAddTraits(isChosen == true ? .isSelected : [])
    .onPointer { isHovered = $0 }
  }

  private var label: some View {
    VStack(alignment: .leading, spacing: 1) {
      Text(option.label).font(.system(size: 13, weight: .medium)).foregroundStyle(.white.opacity(0.92))
      if !option.description.isEmpty {
        Text(option.description).font(.system(size: 11)).foregroundStyle(.white.opacity(0.6)).multilineTextAlignment(.leading).lineLimit(3)
      }
    }
  }
}

private struct WideButton: View {
  let title: String
  let action: () -> Void
  @State private var isHovered = false

  var body: some View {
    Button(action: action) {
      Text(title).font(.system(size: 13)).foregroundStyle(.white.opacity(0.92)).lineLimit(1).minimumScaleFactor(0.8)
        .padding(.horizontal, 8).frame(maxWidth: .infinity).frame(height: 28)
        .background(.white.opacity(isHovered ? 0.22 : 0.14), in: RoundedRectangle(cornerRadius: 8, style: .continuous))
        .contentShape(Rectangle())
    }
    .buttonStyle(.plain)
    .onPointer { isHovered = $0 }
  }
}

private struct IconButton: View {
  let icon: String
  let name: String
  let action: () -> Void
  @State private var isHovered = false

  var body: some View {
    Button(action: action) {
      Image(systemName: icon).font(.system(size: 12, weight: .semibold)).foregroundStyle(.white.opacity(0.95))
        .frame(width: 26, height: 26)
        .background(.white.opacity(isHovered ? 0.28 : 0.18), in: Circle())
        .contentShape(Circle())
    }
    .buttonStyle(.plain).padding(.trailing, 5)
    .help(name).accessibilityLabel(name)
    .onPointer { isHovered = $0 }
  }
}

private struct HeaderButton: View {
  let icon: String
  let name: String
  let action: () -> Void
  @State private var isHovered = false

  var body: some View {
    Button(action: action) {
      Image(systemName: icon).font(.system(size: 11, weight: .semibold)).foregroundStyle(.white.opacity(isHovered ? 0.9 : 0.45))
        .frame(width: 24, height: 24).contentShape(Rectangle())
    }
    .buttonStyle(.plain).help(name).accessibilityLabel(name)
    .onPointer { isHovered = $0 }
  }
}

@_cdecl("agent_card_start")
public func agentCardStart(_ onEvent: @escaping OnEvent) {
  DispatchQueue.main.async {
    AgentCard.shared.model.onEvent = { json in json.withCString(onEvent) }
    AgentCard.shared.start()
  }
}

/// A state as JSON, or "null" for no card
@_cdecl("agent_card_show")
public func agentCardShow(_ json: UnsafePointer<CChar>) {
  let data = Data(bytes: json, count: strlen(json))
  DispatchQueue.main.async {
    do {
      AgentCard.shared.show(try JSONDecoder().decode(AgentState?.self, from: data))
    } catch {
      NSLog("The card of Claude Code: unreadable state: %@", String(describing: error))
    }
  }
}

/// The bundle identifier of the first program with windows among these processes, or nil
@_cdecl("agent_program")
public func agentProgram(_ pids: UnsafePointer<Int32>, _ count: Int32) -> UnsafeMutablePointer<CChar>? {
  UnsafeBufferPointer(start: pids, count: Int(count)).lazy
    .compactMap { NSRunningApplication(processIdentifier: $0) }
    .first { $0.activationPolicy == .regular }?.bundleIdentifier.flatMap { strdup($0) }
}

/// The bundle identifier of the browser that opens pages, and its process, or 0 if it does not run
@_cdecl("agent_browser")
public func agentBrowser(_ pid: UnsafeMutablePointer<Int32>) -> UnsafeMutablePointer<CChar>? {
  pid.pointee = 0
  guard let page = URL(string: "http://127.0.0.1"), let place = NSWorkspace.shared.urlForApplication(toOpen: page),
    let id = Bundle(url: place)?.bundleIdentifier
  else { return nil }
  if let browser = NSRunningApplication.runningApplications(withBundleIdentifier: id).first { pid.pointee = browser.processIdentifier }
  return strdup(id)
}
