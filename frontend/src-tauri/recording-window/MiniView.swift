import SwiftUI

/// The pill. While nothing is recorded it is a thin line that does not catch the eye, during a recording it has six bars.
/// Under the pointer it opens and has buttons.
struct MiniView: View {
  private static let line = CGSize(width: 44, height: 8)
  private static let small = CGSize(width: 58, height: 30)
  private static let large = CGSize(width: 144, height: 40)
  /// The line is thin, so the pointer only has to come near it. More than the gap to the edge of the screen, where a quick
  /// pointer ends.
  private static let reach = 6.0
  private static let nameHeight = 32.0

  static func size(isOpen: Bool, isIdle: Bool) -> CGSize { isOpen ? large : isIdle ? line : small }

  private enum Target { case modes, record, window, stop }

  @ObservedObject var model: Model
  @ObservedObject var stage: Stage
  @State private var isOpen = false
  /// The parts come one after another: the shape first, then the button, then the wave
  @State private var isButtonShown = false
  @State private var isWaveShown = true
  /// The button under the pointer, and the one whose name is shown
  @State private var pointed: Target?
  @State private var named: Target?

  private var state: WindowState { stage.miniFarewell ?? model.state }
  private var alignment: Alignment {
    let edge = stage.miniEdge
    return Alignment(
      horizontal: edge.x == 0 ? .leading : edge.x == 1 ? .trailing : .center,
      vertical: edge.y == 0 ? .bottom : edge.y == 1 ? .top : .center)
  }
  private var isIdle: Bool { state.phase == .idle }
  private var isLine: Bool { isIdle && !isOpen }
  private var size: CGSize { Self.size(isOpen: isOpen, isIdle: isIdle) }

  var body: some View {
    ZStack(alignment: alignment) {
      ZStack {
        Capsule(style: .continuous).fill(.black.opacity(isLine ? 0.42 : 0.78))
        Capsule(style: .continuous).strokeBorder(.white.opacity(isLine ? 0.16 : 0.22))
      }
      .frame(width: size.width, height: size.height)
      .accessibilityElement(children: .ignore)
      .accessibilityLabel(status)
      .accessibilityAction(named: isIdle ? "Start recording" : "Stop recording") {
        if isIdle || model.isRunning { model.send(isIdle ? "start" : "stop") }
      }
      .accessibilityAction(named: "Expand window") { Controller.shared.expand() }
      .accessibilityActions {
        if isIdle {
          Button("Choose the mode of dictation") { model.send("showModes") }
        }
      }
      // Always at its last place, while the shape opens around it: a quick click must not hit the next button
      Group {
        if isOpen {
          Group {
            if isIdle {
              offers.modifier(Blurred(isHidden: !isButtonShown, radius: 3)).transition(.blurred)
            } else {
              HStack(spacing: 0) {
                stop.modifier(Blurred(isHidden: !isButtonShown, radius: 3)).scaleEffect(isButtonShown ? 1 : 0.75)
                content(.hovered).help(status).modifier(Blurred(isHidden: !isWaveShown)).frame(maxWidth: .infinity)
              }
              .padding(.leading, 4)
              .padding(.trailing, 6)
              .transition(.blurred)
            }
          }
          .animation(.easeOut(duration: 0.18), value: isIdle)
          .frame(width: Self.large.width, height: Self.large.height)
        } else if !isIdle {
          content(.mini)
            .modifier(Blurred(isHidden: !isWaveShown || stage.isContentHidden && stage.isMiniShown))
            .frame(width: Self.small.width, height: Self.small.height)
            .transition(.blurred)
        }
      }
      .accessibilityHidden(true)
    }
    .frame(width: MiniPanel.size.width - 2 * MiniPanel.margin, height: MiniPanel.size.height - 2 * MiniPanel.margin, alignment: alignment)
    // The buttons fade more slowly than the pill gets narrow
    .mask(alignment: alignment) { Capsule(style: .continuous).frame(width: size.width, height: size.height) }
    .animation(.pill, value: isIdle)
    .overlay(alignment: alignment) { name.offset(y: nameWay) }
    .modifier(Presence(isShown: stage.isMiniShown))
    // As large as the pill will be: it must not close under a pointer that is quicker than its shape
    .background(alignment: alignment) {
      Pointer { inside in
        model.setPointer(inside, in: .mini)
        setOpen(inside)
      }
      .padding(isIdle ? -Self.reach : 0)
      .frame(width: size.width, height: size.height)
      .transaction { $0.animation = nil }
    }
    .environment(\.colorScheme, .dark)
    .onChange(of: stage.isMiniShown) { _, shown in
      guard !shown else { return }
      if isOpen { setOpen(false) }
      pointed = nil
      named = nil
    }
    .onChange(of: isIdle) {
      // The button under the pointer is another one now
      pointed = nil
      named = nil
      Controller.shared.followShadow()
    }
    .onChange(of: shownName) { Controller.shared.followShadow() }
    .task(id: pointed) {
      // The names wait for a pointer that rests. From one button to the next they change at once.
      guard (try? await Task.sleep(for: .milliseconds(pointed == nil ? 60 : named == nil ? 350 : 0))) != nil else { return }
      withAnimation(.easeOut(duration: pointed == nil ? 0.1 : 0.16)) { named = pointed }
    }
  }

  private var status: String {
    if state.kind == .dictation { return state.phase == .processing ? state.message ?? "The dictation is being written" : warning ?? "Dictating" }
    return switch state.phase {
    case .idle, .failed: "Tandem does not record"
    case .starting: "The recording starts"
    case .recording: state.micSilent ? "Recording, the microphone is silent" : "Recording"
    case .paused: "Recording paused"
    case .processing: "The recording is being saved"
    }
  }

  /// Nothing can write what is said
  private var warning: String? { state.kind == .dictation && state.phase == .recording ? state.message : nil }

  private func setOpen(_ open: Bool) {
    Controller.shared.followShadow()
    withAnimation(.easeIn(duration: 0.1)) {
      isWaveShown = false
      isButtonShown = false
    }
    withAnimation(.pill) { isOpen = open }
    if open { withAnimation(.easeOut(duration: 0.14).delay(0.18)) { isButtonShown = true } }
    withAnimation(.easeOut(duration: 0.18).delay(open ? 0.28 : 0.24)) { isWaveShown = true }
  }

  @ViewBuilder private func content(_ look: WaveLook) -> some View {
    if look == .hovered, state.phase == .processing, let progress = state.progress {
      Percent(value: progress).font(.system(size: 12, weight: .medium)).foregroundStyle(.white.opacity(0.9))
    } else if state.phase == .paused {
      Image(systemName: "pause.fill").font(.system(size: 11)).foregroundStyle(.orange)
    } else if warning != nil {
      Image(systemName: "exclamationmark.triangle.fill").font(.system(size: 11)).foregroundStyle(.orange)
    } else if state.micSilent {
      Image(systemName: "mic.slash.fill").font(.system(size: 12)).foregroundStyle(.orange)
    } else {
      Wave(look: look, sound: model.sound, mode: state.phase == .processing ? .processing : .sound)
        .fixedSize()
        .opacity(state.phase == .starting ? 0.35 : 1)
    }
  }

  /// A dictation has its keys, and is in the large window.
  private var offers: some View {
    HStack(spacing: 0) {
      PillButton(icon: "doc.text", name: "Choose the mode of dictation") { model.send("showModes") } onPoint: { point(.modes, $0) }
      PillButton(icon: "record.circle", name: "Start recording", size: 16) { model.send("start") } onPoint: { point(.record, $0) }
      PillButton(icon: "arrow.up.left.and.arrow.down.right", name: "Open the large window") { Controller.shared.openIdle() } onPoint: { point(.window, $0) }
    }
  }

  private var stop: some View {
    let red = Color(red: 0.95, green: 0.33, blue: 0.31)
    return Button { model.send("stop") } label: {
      Image(systemName: "stop.fill")
        .font(.system(size: 13))
        .foregroundStyle(red)
        .frame(width: 40, height: 32)
        .background(red.opacity(0.32), in: Capsule(style: .continuous))
        .contentShape(Rectangle())
    }
    .buttonStyle(.plain)
    .disabled(!model.isRunning)
    .accessibilityLabel("Stop recording")
    .onPointer { point(.stop, $0) }
  }

  private func point(_ target: Target, _ inside: Bool) {
    if inside { pointed = target } else if pointed == target { pointed = nil }
  }

  /// From the edge that the pill sticks to, over the open pill and a gap, towards the middle of the screen
  private var nameWay: Double {
    let gap = 7.0
    return switch stage.miniEdge.y {
    case 0: -Self.large.height - gap
    case 1: Self.large.height + gap
    default: (Self.large.height + Self.nameHeight) / 2 + gap
    }
  }

  private var shownName: Target? { isOpen && (named != .stop || model.isRunning) ? named : nil }

  /// What the button under the pointer does, with its keys. The tips of macOS come only in the active program.
  @ViewBuilder private var name: some View {
    if let shownName {
      HStack(spacing: 8) {
        Text(title(shownName)).font(.system(size: 12)).foregroundStyle(.white.opacity(0.85))
        if shownName == .record || shownName == .stop, let keys { Keycap(text: keys) }
      }
      .padding(.horizontal, 10)
      .frame(height: Self.nameHeight)
      .background(.black.opacity(0.78), in: RoundedRectangle(cornerRadius: 9, style: .continuous))
      .overlay(RoundedRectangle(cornerRadius: 9, style: .continuous).strokeBorder(.white.opacity(0.14)))
      .fixedSize()
      .transition(.blurred)
      .allowsHitTesting(false)
      .accessibilityHidden(true)
    }
  }

  private func title(_ target: Target) -> String {
    switch target {
    case .modes: "Mode of dictation"
    case .record: "Record a meeting"
    case .window: "Large window"
    case .stop: "Stop"
    }
  }

  private var keys: String? {
    let caps = Shortcut.caps(state.shortcut)
    return caps.isEmpty ? nil : caps.joined()
  }
}

struct PillButton: View {
  let icon: String
  let name: String
  var size = 13.0
  let action: () -> Void
  let onPoint: (Bool) -> Void
  @State private var isHovered = false

  var body: some View {
    Button(action: action) {
      Image(systemName: icon)
        .font(.system(size: size, weight: .medium))
        .foregroundStyle(.white.opacity(isHovered ? 1 : 0.8))
        .frame(width: 40, height: 32)
        .background(.white.opacity(isHovered ? 0.18 : 0), in: Capsule(style: .continuous))
        // Without a gap to the next one
        .frame(width: 44, height: 40)
        .contentShape(Rectangle())
    }
    .buttonStyle(.plain)
    .accessibilityLabel(name)
    .onPointer { inside in
      withAnimation(.easeOut(duration: 0.1)) { isHovered = inside }
      onPoint(inside)
    }
  }
}
