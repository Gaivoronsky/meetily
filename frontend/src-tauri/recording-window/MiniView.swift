import SwiftUI

/// The pill: six bars, and under the pointer the button to stop.
struct MiniView: View {
  static let small = CGSize(width: 58, height: 30)
  static let large = CGSize(width: 142, height: 38)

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
  private var size: CGSize { isOpen ? Self.large : Self.small }

  var body: some View {
    ZStack {
      Capsule(style: .continuous).fill(.black.opacity(0.78))
      Capsule(style: .continuous).strokeBorder(.white.opacity(0.22))
      if isOpen {
        HStack(spacing: 0) {
          button.modifier(Blurred(isHidden: !isButtonShown, radius: 3)).scaleEffect(isButtonShown ? 1 : 0.75)
          content(.hovered).modifier(Blurred(isHidden: !isWaveShown)).frame(maxWidth: .infinity)
        }
        .padding(.leading, 3)
        .padding(.trailing, 6)
        .frame(width: Self.large.width, height: Self.large.height)
      } else {
        content(.mini).modifier(Blurred(isHidden: !isWaveShown || stage.isContentHidden && stage.isMiniShown))
      }
    }
    .frame(width: size.width, height: size.height)
    .contentShape(Capsule())
    .accessibilityElement(children: .ignore)
    .accessibilityLabel(status)
    .accessibilityAction(named: state.phase == .idle ? "Start recording" : "Stop recording") {
      if state.phase == .idle || model.isRunning { model.send(state.phase == .idle ? "start" : "stop") }
    }
    .accessibilityAction(named: "Expand window") { Controller.shared.expand() }
    .onPointer { inside in
      model.setPointer(inside, in: .mini)
      setOpen(inside)
    }
    .modifier(Presence(isShown: stage.isMiniShown))
    .frame(width: MiniPanel.size.width - 2 * MiniPanel.margin, height: MiniPanel.size.height - 2 * MiniPanel.margin, alignment: alignment)
    .environment(\.colorScheme, .dark)
    .onChange(of: stage.isMiniShown) { _, shown in if !shown { isOpen = false; isButtonShown = false; isWaveShown = true } }
  }

  private var status: String {
    if state.kind == .dictation { return state.phase == .processing ? "The dictation is being written" : "Dictating" }
    return switch state.phase {
    case .idle, .failed: "Meetily does not record"
    case .starting: "The recording starts"
    case .recording: state.micSilent ? "Recording, the microphone is silent" : "Recording"
    case .paused: "Recording paused"
    case .processing: "The recording is being saved"
    }
  }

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
    if state.phase == .idle {
      if look == .hovered {
        HStack(spacing: 4) {
          Text("Record").font(.system(size: 12, weight: .medium)).foregroundStyle(.white.opacity(0.9))
          Spacer(minLength: 0)
          CornerButton(icon: "arrow.up.left.and.arrow.down.right") { Controller.shared.openIdle() }.accessibilityLabel("Open the large window").scaleEffect(0.8).frame(width: 26)
        }
        .padding(.leading, 12)
      } else {
        Wave(look: look, sound: model.sound).fixedSize().opacity(0.55)
      }
    } else if state.phase == .paused {
      Image(systemName: "pause.fill").font(.system(size: 11)).foregroundStyle(.orange)
    } else if state.micSilent {
      Image(systemName: "mic.slash.fill").font(.system(size: 12)).foregroundStyle(.orange)
    } else {
      Wave(look: look, sound: model.sound, mode: state.phase == .processing ? .processing : .sound)
        .fixedSize()
        .opacity(state.phase == .starting ? 0.35 : 1)
    }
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
    .accessibilityLabel(isIdle ? "Start recording" : "Stop recording")
  }
}
