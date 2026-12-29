import SwiftUI

/// The pill: six bars, and under the pointer the button to stop.
struct MiniView: View {
  private static let small = CGSize(width: 58, height: 30)
  private static let large = CGSize(width: 142, height: 38)
  /// Without a recording it offers more
  private static let wide = CGSize(width: 172, height: 38)

  static func size(isOpen: Bool, isWide: Bool) -> CGSize { !isOpen ? small : isWide ? wide : large }

  @ObservedObject var model: Model
  @ObservedObject var stage: Stage
  @State private var isOpen = false
  /// The parts come one after another: the shape first, then the button, then the wave
  @State private var isButtonShown = false
  @State private var isWaveShown = true

  private var state: WindowState { stage.miniFarewell ?? model.state }
  private var alignment: Alignment {
    let edge = stage.miniEdge
    return Alignment(
      horizontal: edge.x == 0 ? .leading : edge.x == 1 ? .trailing : .center,
      vertical: edge.y == 0 ? .bottom : edge.y == 1 ? .top : .center)
  }
  private var size: CGSize { Self.size(isOpen: isOpen, isWide: stage.isMiniWide) }

  var body: some View {
    ZStack {
      Capsule(style: .continuous).fill(.black.opacity(0.78))
      Capsule(style: .continuous).strokeBorder(.white.opacity(0.22))
      if isOpen {
        HStack(spacing: 0) {
          button.modifier(Blurred(isHidden: !isButtonShown, radius: 3)).scaleEffect(isButtonShown ? 1 : 0.75)
          Group {
            if state.phase == .idle { offers.transition(.blurred) } else { content(.hovered).help(status).transition(.blurred) }
          }
          .modifier(Blurred(isHidden: !isWaveShown)).frame(maxWidth: .infinity)
        }
        .animation(.easeOut(duration: 0.18), value: state.phase == .idle)
        .padding(.leading, 3)
        .padding(.trailing, 6)
        .frame(width: size.width, height: size.height)
      } else {
        content(.mini).modifier(Blurred(isHidden: !isWaveShown || stage.isContentHidden && stage.isMiniShown))
      }
    }
    .frame(width: size.width, height: size.height)
    // The buttons fade more slowly than the pill gets narrow
    .clipShape(Capsule(style: .continuous))
    .contentShape(Capsule())
    .accessibilityElement(children: .ignore)
    .accessibilityLabel(status)
    .accessibilityAction(named: state.phase == .idle ? "Start recording" : "Stop recording") {
      if state.phase == .idle || model.isRunning { model.send(state.phase == .idle ? "start" : "stop") }
    }
    .accessibilityAction(named: "Expand window") { Controller.shared.expand() }
    .accessibilityActions {
      if state.phase == .idle {
        Button("Start a dictation") { model.send("dictate") }
        Button("Choose the mode of dictation") { model.send("showModes") }
      }
    }
    .onPointer { inside in
      model.setPointer(inside, in: .mini)
      setOpen(inside)
    }
    .modifier(Presence(isShown: stage.isMiniShown))
    .frame(width: MiniPanel.size.width - 2 * MiniPanel.margin, height: MiniPanel.size.height - 2 * MiniPanel.margin, alignment: alignment)
    .environment(\.colorScheme, .dark)
    // It gets wider under the pointer, but never smaller: Stop is where the click was that has started
    .onChange(of: state.phase == .idle) { _, isIdle in
      guard isIdle && isOpen else { return }
      Controller.shared.followShadow()
      withAnimation(isMotionReduced ? nil : .pill) { stage.isMiniWide = true }
    }
    .onChange(of: stage.isMiniShown) { _, shown in if !shown { isOpen = false; isButtonShown = false; isWaveShown = true } }
  }

  private var status: String {
    if state.kind == .dictation { return state.phase == .processing ? state.message ?? "The dictation is being written" : warning ?? "Dictating" }
    return switch state.phase {
    case .idle, .failed: "Meetily does not record"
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
    withAnimation(.pill) {
      if open { stage.isMiniWide = state.phase == .idle }
      isOpen = open
    }
    if open { withAnimation(.easeOut(duration: 0.14).delay(0.18)) { isButtonShown = true } }
    withAnimation(.easeOut(duration: 0.18).delay(open ? 0.28 : 0.24)) { isWaveShown = true }
  }

  @ViewBuilder private func content(_ look: WaveLook) -> some View {
    if state.phase == .idle {
      Wave(look: look, sound: model.sound).fixedSize().opacity(0.55)
    } else if look == .hovered, state.phase == .processing, let progress = state.progress {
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

  /// Besides the button for a recording
  private var offers: some View {
    HStack(spacing: 2) {
      PillButton(icon: "mic.fill", name: withKeys("Start a dictation", state.dictationShortcut)) { model.send("dictate") }
      PillButton(icon: "doc.text", name: "Choose the mode of dictation") { model.send("showModes") }
      PillButton(icon: "arrow.up.left.and.arrow.down.right", name: "Open the large window") { Controller.shared.openIdle() }
    }
  }

  private var buttonHelp: String { withKeys(state.phase == .idle ? "Start a recording" : "Stop", state.shortcut) }

  private func withKeys(_ name: String, _ shortcut: String?) -> String {
    let keys = Shortcut.caps(shortcut).joined(separator: " ")
    return keys.isEmpty ? name : "\(name) (\(keys))"
  }

  private var button: some View {
    let isIdle = state.phase == .idle
    let red = Color(red: 0.95, green: 0.33, blue: 0.31)
    return Button { model.send(isIdle ? "start" : "stop") } label: {
      Image(systemName: isIdle ? "record.circle.fill" : "stop.fill")
        .font(.system(size: isIdle ? 15 : 13))
        .foregroundStyle(red)
        .frame(width: 40, height: 32)
        .background(red.opacity(0.32), in: RoundedRectangle(cornerRadius: 16, style: .continuous))
        .contentShape(Rectangle())
    }
    .buttonStyle(.plain)
    .disabled(!isIdle && !model.isRunning)
    .help(buttonHelp)
    .accessibilityLabel(isIdle ? "Start recording" : "Stop recording")
  }
}

struct PillButton: View {
  let icon: String
  let name: String
  let action: () -> Void
  @State private var isHovered = false

  var body: some View {
    Button(action: action) {
      Image(systemName: icon)
        .font(.system(size: 13, weight: .medium))
        .foregroundStyle(.white.opacity(isHovered ? 0.95 : 0.6))
        .frame(width: 36, height: 32)
        .contentShape(Rectangle())
    }
    .buttonStyle(.plain)
    .help(name)
    .accessibilityLabel(name)
    .onPointer { inside in withAnimation(.easeOut(duration: 0.1)) { isHovered = inside } }
  }
}
