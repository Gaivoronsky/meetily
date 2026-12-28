import SwiftUI

/// Appears with a small jump, leaves into a blur. The window itself fades at the same time, see Controller.
struct Presence: ViewModifier {
  let isShown: Bool
  @State private var scale = 0.98
  @State private var blur = 0.0

  func body(content: Content) -> some View {
    content
      .blur(radius: blur)
      .scaleEffect(scale)
      .onChange(of: isShown, initial: true) { _, shown in
        if shown {
          blur = 0
          if isMotionReduced { scale = 1 } else { withAnimation(.arrive) { scale = 1 } }
        } else if !isMotionReduced {
          withAnimation(.leave) {
            blur = 9
            scale = 0.98
          }
        }
      }
  }
}

struct ClassicView: View {
  static let size = CGSize(width: 430, height: 122)
  private static let radius = 25.0
  /// More templates are scrolled
  private static let mostRows = 12

  static func listHeight(_ templates: Int) -> Double {
    templates > mostRows ? Double(mostRows) * 40 + 24 : Double(templates) * 40 + 12
  }

  @ObservedObject var model: Model
  @ObservedObject var stage: Stage

  private var state: WindowState { stage.classicFarewell ?? model.state }
  private var isRunning: Bool { state.phase.isRunning }
  private var isDictation: Bool { state.kind == .dictation }
  private var chooserName: String { isDictation ? "Mode" : "Template of the summary" }
  private var isAsking: Bool { stage.classicFarewell == nil ? model.isAskingToDiscard : stage.wasAsking }
  private var keys: [String] { state.shortcut.flatMap(Shortcut.init)?.caps ?? [] }

  var body: some View {
    VStack(spacing: 0) {
      upper
        .frame(width: Self.size.width, height: model.isChoosingTemplate ? Self.listHeight(state.templates.count) : 78, alignment: .top)
        .clipped()
        .overlay(alignment: .topTrailing) { shrink }
      bar
        .frame(width: 414, height: 36)
        .background(.black.opacity(0.22), in: UnevenRoundedRectangle(
          topLeadingRadius: 8, bottomLeadingRadius: 17, bottomTrailingRadius: 17, topTrailingRadius: 8, style: .continuous))
        .geometryGroup()
        .padding(.bottom, 8)
    }
    .modifier(Blurred(isHidden: stage.isContentHidden && stage.isClassicShown))
    .background {
      Glass(radius: Self.radius)
      RoundedRectangle(cornerRadius: Self.radius, style: .continuous).fill(.black.opacity(0.6))
    }
    .overlay {
      RoundedRectangle(cornerRadius: Self.radius, style: .continuous).strokeBorder(.white.opacity(0.1))
      RoundedRectangle(cornerRadius: Self.radius + 0.5, style: .continuous).stroke(.black.opacity(0.7), lineWidth: 0.5).padding(-0.5)
    }
    .onPointer { model.setPointer($0, in: .classic) }
    .modifier(Presence(isShown: stage.isClassicShown))
    .animation(.spring(response: 0.3, dampingFraction: 0.9), value: model.isChoosingTemplate)
    .environment(\.colorScheme, .dark)
  }

  // MARK: Above the bar

  @ViewBuilder private var upper: some View {
    ZStack(alignment: .top) {
      if model.isChoosingTemplate {
        ScrollView { templates }
          .scrollDisabled(state.templates.count <= Self.mostRows)
          .frame(height: Self.listHeight(state.templates.count))
          .transition(.blurred)
      } else if isAsking {
        message(isDictation ? "Discard this dictation?" : "Discard this recording?", isDictation ? "What you said will be lost." : "Its files go to the Trash.").transition(.blurred)
      } else if state.phase == .failed && state.isText {
        ScrollView {
          Text(state.message ?? "").font(.system(size: 13)).foregroundStyle(.white.opacity(0.92)).textSelection(.enabled)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .frame(width: 390, height: 60).padding(.top, 12)
        .transition(.blurred)
      } else if state.phase == .failed {
        message(state.title ?? (state.savingFailed ? "The meeting was not saved" : "The recording did not start"), state.message ?? "Open Meetily to see why.").transition(.blurred)
      } else if state.phase == .idle {
        HStack(spacing: 4) {
          Text("Start recording").font(.system(size: 13)).foregroundStyle(.white.opacity(0.9)).padding(.trailing, 4)
          ForEach(keys, id: \.self) { Keycap(text: $0) }
        }
        .frame(width: Self.size.width, height: 80)
        .contentShape(Rectangle())
        .onTapGesture { model.send("start") }
      } else if state.liveText && !model.text.isEmpty && state.phase != .processing {
        LiveText(text: model.text, sound: model.sound)
          .frame(width: 380, height: 56, alignment: .topLeading)
          .padding(.trailing, 10)
          .padding(.top, 14)
          .contentShape(Rectangle())
          .onTapGesture(perform: switchText)
          .transition(.blurred)
      } else {
        Wave(look: .classic, sound: model.sound, mode: state.phase == .processing ? .processing : .sound)
          .fixedSize()
          .opacity(state.phase == .starting ? 0.35 : state.phase == .paused ? 0.6 : 1)
          .frame(width: Self.size.width, height: 88)
          .contentShape(Rectangle())
          .onTapGesture(perform: switchText)
          .transition(.blurred)
      }
    }
    .animation(.easeOut(duration: 0.18), value: isAsking)
    .animation(.easeOut(duration: 0.12), value: state.phase)
    .animation(.easeOut(duration: 0.18), value: state.liveText && !model.text.isEmpty)
  }

  private func switchText() {
    guard model.isRunning else { return }
    model.state.liveText.toggle()
    model.send("liveText", ["value": model.state.liveText])
  }

  private func message(_ title: String, _ details: String) -> some View {
    VStack(spacing: 3) {
      Text(title).font(.system(size: 14, weight: .medium)).foregroundStyle(.white.opacity(0.95))
      Text(details).font(.system(size: 12)).foregroundStyle(.white.opacity(0.6)).lineLimit(2).multilineTextAlignment(.center)
    }
    .frame(width: 370, height: 84)
  }

  private var templates: some View {
    VStack(spacing: 4) {
      ForEach(state.templates) { template in
        TemplateRow(
          name: template.name, isChosen: template.id == state.template, isFirst: template == state.templates.first, isMarked: template.id == (state.choosing ?? model.markedTemplate)
        ) {
          model.choose(template)
        }
      }
    }
    .padding(8)
  }

  @ViewBuilder private var shrink: some View {
    if !model.isChoosingTemplate && !isAsking && state.phase != .failed && state.phase != .idle {
      CornerButton(icon: "arrow.down.right.and.arrow.up.left") {
        model.state.style = .mini
        model.send("style", ["value": "mini"])
        Controller.shared.refresh()
      }
      .help("Make it small")
      .accessibilityLabel("Make it small")
      .transition(.opacity)
    }
  }

  // MARK: Bar

  private var warning: (text: String, icon: String)? {
    guard isRunning else { return nil }
    if let message = state.message { return (message, "exclamationmark.triangle.fill") }
    return state.micSilent ? ("Microphone silent", "mic.slash.fill") : nil
  }

  private var bar: some View {
    HStack(spacing: 0) {
      if let warning, !isAsking && !model.isChoosingTemplate {
        Label(warning.text, systemImage: warning.icon)
          .font(.system(size: 12)).lineLimit(1).foregroundStyle(.orange).padding(.leading, 12)
          .help(warning.text)
          .transition(.blurred)
      } else {
        BarIcon(isOpen: model.isChoosingTemplate) { model.isChoosingTemplate.toggle() }
          .disabled(state.templates.isEmpty || isAsking)
          .opacity(state.phase == .starting || state.phase == .processing ? 0.6 : 1)
          .help(chooserName)
          .accessibilityLabel(chooserName)
        let isExplained = state.phase == .processing && state.message != nil
        if isDictation && !model.isChoosingTemplate && state.phase != .failed && !isExplained {
          Text(state.templates.first { $0.id == state.template }?.name ?? "")
            .font(.system(size: 13)).foregroundStyle(.white.opacity(0.7)).lineLimit(1).padding(.leading, 2)
            .contentTransition(.opacity)
            .onTapGesture { model.isChoosingTemplate = true }
        } else if isRunning && !model.isChoosingTemplate {
          Clock(model: model, last: stage.classicFarewell?.elapsed)
            .font(.system(size: 13))
            .foregroundStyle(state.phase == .paused ? AnyShapeStyle(.orange) : AnyShapeStyle(.white.opacity(0.55)))
            .padding(.leading, 2)
        } else if state.phase == .processing, let message = state.message {
          Text(message).font(.system(size: 13)).foregroundStyle(.white.opacity(0.55)).lineLimit(1).padding(.leading, 2)
        }
      }
      Spacer(minLength: 8)
      actions
    }
    .padding(.trailing, 6)
    .animation(.easeOut(duration: 0.15), value: warning?.text)
  }

  private var cancelKeys: [String] {
    guard isDictation, let shortcut = state.cancelShortcut else { return ["esc"] }
    return Shortcut(shortcut)?.caps ?? ["esc"]
  }

  @ViewBuilder private var actions: some View {
    if isAsking {
      Action(title: "Discard", color: Color(red: 1, green: 0.45, blue: 0.4), strength: 0.9) { model.discard() }
      Action(title: isDictation ? "Keep talking" : "Keep recording", keys: cancelKeys) { model.cancel() }
    } else if model.isChoosingTemplate {
      Action(title: "Back", keys: ["esc"]) { model.cancel() }
    } else {
      if isRunning {
        Group {
          if !isDictation {
            Action(title: state.phase == .paused ? "Resume" : "Pause") {
              model.send(state.phase == .paused ? "resume" : "pause")
            }
          }
          Action(title: "Stop", keys: keys) { model.send("stop") }
        }
        .transition(.opacity)
      }
      if state.phase == .failed && state.isText {
        Action(title: "Copy") { model.send("copy") }
      }
      let isRecording = isRunning || state.phase == .starting
      Action(title: isRecording ? "Cancel" : "Close", keys: isRecording ? cancelKeys : ["esc"], areKeysDim: !model.isPointerInside) {
        if state.phase == .processing || state.phase == .idle { Controller.shared.close() } else { model.cancel() }
      }
      .opacity(state.phase == .starting || state.phase == .processing ? 0.6 : 1)
    }
  }
}

struct TemplateRow: View {
  let name: String
  let isChosen: Bool
  let isFirst: Bool
  /// By the keys
  let isMarked: Bool
  let action: () -> Void
  @State private var isHovered = false

  var body: some View {
    Button(action: action) {
      HStack(spacing: 12) {
        Image(systemName: "doc.text").font(.system(size: 13)).foregroundStyle(.white.opacity(0.55)).frame(width: 18)
        Text(name).font(.system(size: 13)).foregroundStyle(.white.opacity(0.85)).lineLimit(1)
        Spacer()
        if isChosen { Image(systemName: "checkmark").font(.system(size: 12, weight: .semibold)).foregroundStyle(.white) }
      }
      .padding(.horizontal, 14)
      .frame(height: 36)
      .background(
        isMarked ? AnyShapeStyle(.white.opacity(0.18)) : isHovered ? AnyShapeStyle(.white.opacity(0.08)) : AnyShapeStyle(.black.opacity(0.22)),
        in: UnevenRoundedRectangle(
          topLeadingRadius: isFirst ? 17 : 8, bottomLeadingRadius: 8, bottomTrailingRadius: 8,
          topTrailingRadius: isFirst ? 17 : 8, style: .continuous))
      .contentShape(Rectangle())
    }
    .buttonStyle(.plain)
    .accessibilityAddTraits(isChosen ? .isSelected : [])
    .onPointer { isHovered = $0 }
  }
}

/// The template of the next summary
struct BarIcon: View {
  let isOpen: Bool
  let action: () -> Void
  @State private var isHovered = false

  var body: some View {
    Button(action: action) {
      Image(systemName: "doc.text")
        .font(.system(size: 14))
        .foregroundStyle(.white.opacity(isHovered || isOpen ? 0.95 : 0.55))
        .frame(width: 36, height: 36)
        .contentShape(Rectangle())
    }
    .buttonStyle(.plain)
    .onPointer { isHovered = $0 }
  }
}

struct CornerButton: View {
  let icon: String
  let action: () -> Void
  @State private var isHovered = false

  var body: some View {
    Button(action: action) {
      Image(systemName: icon)
        .font(.system(size: 14, weight: .semibold))
        .foregroundStyle(.white.opacity(isHovered ? 0.8 : 0.25))
        .frame(width: 34, height: 34)
        .contentShape(Rectangle())
    }
    .buttonStyle(.plain)
    .padding(.top, 2)
    .padding(.trailing, 3)
    .onPointer { inside in withAnimation(.easeOut(duration: 0.1)) { isHovered = inside } }
  }
}
