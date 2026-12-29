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
  /// Of the part above the bar, without a list or a long text
  static let lowest = 78.0
  /// Longer texts are scrolled
  private static let highest = 300.0
  private static let textWidth = 390.0
  private static let radius = 25.0
  /// More templates are scrolled
  private static let mostRows = 12

  static func listHeight(_ rows: Int) -> Double {
    rows > mostRows ? Double(mostRows) * 40 + 24 : Double(rows) * 40 + 12
  }

  /// The part above the bar is as high as the open list with its `rows` or the finished text needs it.
  static func upperHeight(_ state: WindowState, rows: Int?) -> Double {
    if let rows { return listHeight(rows) }
    guard state.phase == .failed && state.isText, let text = state.message else { return lowest }
    // More does not fit anyway
    let box = (String(text.prefix(3000)) as NSString).boundingRect(
      with: CGSize(width: textWidth, height: .greatestFiniteMagnitude), options: [.usesLineFragmentOrigin, .usesFontLeading],
      attributes: [.font: NSFont.systemFont(ofSize: 13)])
    return min(max(box.height.rounded(.up) + 26, lowest), highest)
  }

  @ObservedObject var model: Model
  @ObservedObject var stage: Stage

  private var state: WindowState { stage.classicFarewell ?? model.state }
  /// A window that was there only for the list fades with it. Without the list it would tell of a failure.
  private var isChoosing: Bool { stage.classicFarewell?.isListFromRust ?? model.isChoosingTemplate }
  private var list: [Template] { stage.classicFarewell?.templates ?? model.list }
  private var chosen: String { stage.classicFarewell?.template ?? model.chosen }
  private var upperHeight: Double { Self.upperHeight(state, rows: isChoosing ? list.count : nil) }
  private var isRunning: Bool { state.phase.isRunning }
  private var isDictation: Bool { state.kind == .dictation }
  private var chooserName: String { isDictation ? modeChooser : templateChooser }
  private let modeChooser = "Mode"
  private let templateChooser = "Template of the summary"
  /// Nothing can write what is said now, and a click helps
  private var isWithoutModel: Bool { state.phase == .recording && state.offersModels }
  private var isAsking: Bool { stage.classicFarewell == nil ? model.isAskingToDiscard : stage.wasAsking }
  private var keys: [String] { Shortcut.caps(state.shortcut) }
  /// What is said, and after a dictation what the language model writes. The words of a meeting are over when it is saved.
  private var isLiveTextShown: Bool { state.liveText && !model.text.isEmpty && (state.phase != .processing || isDictation) }

  var body: some View {
    VStack(spacing: 0) {
      upper
        .frame(width: Self.size.width, height: upperHeight, alignment: .top)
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
    // What fades belongs to the past: a second click on a mode would choose a template of summaries
    .allowsHitTesting(stage.classicFarewell == nil)
    .onPointer { model.setPointer($0, in: .classic) }
    .modifier(Presence(isShown: stage.isClassicShown))
    .animation(isMotionReduced ? nil : .spring(response: 0.3, dampingFraction: 0.9), value: upperHeight)
    .environment(\.colorScheme, .dark)
  }

  // MARK: Above the bar

  @ViewBuilder private var upper: some View {
    ZStack(alignment: .top) {
      if isChoosing {
        ScrollView { templates }
          .scrollDisabled(list.count <= Self.mostRows)
          .frame(height: Self.listHeight(list.count))
          .transition(.blurred)
      } else if isAsking {
        message(isDictation ? "Discard this dictation?" : "Discard this recording?", isDictation ? "What you said will be lost." : "Its files go to the Trash.").transition(.blurred)
      } else if state.phase == .failed && state.isText {
        ScrollView {
          Text(state.message ?? "").font(.system(size: 13)).foregroundStyle(.white.opacity(0.92)).textSelection(.enabled)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .frame(width: Self.textWidth, height: upperHeight - 18).padding(.top, 12)
        .transition(.blurred)
      } else if state.phase == .failed {
        message(state.title ?? (state.savingFailed ? "The meeting was not saved" : "The recording did not start"), state.message ?? "Open Meetily to see why.").transition(.blurred)
      } else if state.phase == .idle {
        HStack(spacing: 6) {
          // Without modes there is no dictation
          if !state.modes.isEmpty {
            Offer(title: "Dictate", icon: "mic.fill", keys: Shortcut.caps(state.dictationShortcut)) { Controller.shared.start("dictate") }
          }
          Offer(title: "Record a meeting", icon: "record.circle", keys: keys) { Controller.shared.start("start") }
        }
        .padding(.top, 8)
        .frame(width: 414, height: Self.lowest - 6)
      } else if isWithoutModel {
        withoutModel.transition(.blurred)
      } else if isLiveTextShown {
        LiveText(text: model.text, sound: model.sound, isWritten: state.phase == .processing)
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
    .animation(.easeOut(duration: 0.18), value: isLiveTextShown)
    .animation(.easeOut(duration: 0.18), value: isWithoutModel)
  }

  private var withoutModel: some View {
    VStack(spacing: 0) {
      Text(state.message ?? "").font(.system(size: 14, weight: .medium)).foregroundStyle(.white.opacity(0.95)).padding(.top, 16)
      HStack(spacing: 2) {
        Text("What you say is kept as sound.").font(.system(size: 12)).foregroundStyle(.white.opacity(0.6))
        modelOffers
      }
    }
    .frame(width: 400)
  }

  @ViewBuilder private var modelOffers: some View {
    if let size = state.downloadMb { Action(title: "Download it (\(size) MB)", strength: 0.9) { model.send("downloadModel") } }
    // The other models are in the settings
    if state.downloadMb == nil || state.phase == .failed { Action(title: "Choose a model", strength: 0.9) { model.send("openModels") } }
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
      ForEach(list) { template in
        TemplateRow(
          name: template.name, isChosen: template.id == chosen, isFirst: template == list.first, isMarked: template.id == (state.choosing ?? model.markedTemplate)
        ) {
          model.choose(template)
        }
      }
    }
    .padding(8)
  }

  @ViewBuilder private var shrink: some View {
    if !isChoosing && !isAsking && state.phase != .failed && state.phase != .idle {
      CornerButton(icon: "arrow.down.right.and.arrow.up.left") { Controller.shared.shrink() }
        .help("Make it small (⌘ M)")
        .accessibilityLabel("Make it small")
        .transition(.opacity)
    }
  }

  // MARK: Bar

  private var warning: (text: String, icon: String)? {
    guard isRunning && !isWithoutModel else { return nil }
    if let message = state.message { return (message, "exclamationmark.triangle.fill") }
    return state.micSilent ? ("Microphone silent", "mic.slash.fill") : nil
  }

  private var bar: some View {
    HStack(spacing: 0) {
      if let warning, !isAsking && !isChoosing {
        Label(warning.text, systemImage: warning.icon)
          .font(.system(size: 12)).lineLimit(1).foregroundStyle(.orange).padding(.leading, 12)
          .help(warning.text)
          .transition(.blurred)
      } else if state.phase == .idle && !isChoosing {
        // The modes of a dictation and the templates of a meeting
        if !state.modes.isEmpty {
          Chooser(value: name(of: state.mode, in: state.modes), name: modeChooser) { model.openList(ofModes: true) }
        }
        Chooser(value: name(of: state.template, in: state.templates), name: templateChooser) { model.openList() }
      } else {
        BarIcon(isOpen: isChoosing) { if isChoosing { model.cancel() } else { model.openList() } }
          .disabled(state.templates.isEmpty || isAsking)
          .opacity(state.phase == .starting || state.phase == .processing ? 0.6 : 1)
          .help(chooserName)
          .accessibilityLabel(chooserName)
        let isExplained = state.phase == .processing && state.message != nil
        if isDictation && !isChoosing && state.phase != .failed && !isExplained {
          subject
        } else if isRunning && !isChoosing {
          Clock(model: model, last: stage.classicFarewell?.elapsed)
            .font(.system(size: 13))
            .foregroundStyle(state.phase == .paused ? AnyShapeStyle(.orange) : AnyShapeStyle(.white.opacity(0.55)))
            .padding(.leading, 2)
        } else if state.phase == .processing, let message = state.message {
          Text(message).font(.system(size: 13)).foregroundStyle(.white.opacity(0.55)).lineLimit(1).padding(.leading, 2)
        }
        if state.phase == .processing, let progress = state.progress {
          Percent(value: progress).font(.system(size: 13)).foregroundStyle(.white.opacity(0.55)).padding(.leading, 8).fixedSize().transition(.blurred)
        }
      }
      Spacer(minLength: 8)
      actions
    }
    .padding(.trailing, 6)
    .animation(.easeOut(duration: 0.15), value: warning?.text)
    .animation(.easeOut(duration: 0.18), value: state.captured)
    .animation(.easeOut(duration: 0.18), value: state.progress == nil)
  }

  private func name(of id: String, in list: [Template]) -> String { list.first { $0.id == id }?.name ?? "" }

  /// The mode of a dictation, what the language model gets besides the words, and where the dictation began
  @ViewBuilder private var subject: some View {
    Text(name(of: state.template, in: state.templates))
      .font(.system(size: 13)).foregroundStyle(.white.opacity(0.7)).lineLimit(1).padding(.leading, 2)
      .contentTransition(.opacity)
      .layoutPriority(1)
      .onTapGesture { model.openList() }
    ForEach(state.captured, id: \.self) { captured in
      Image(systemName: captured.icon).font(.system(size: 11)).foregroundStyle(.white.opacity(0.55)).padding(.leading, 7)
        .help(captured.name).accessibilityLabel(captured.name)
        .transition(.blurred)
    }
    if let place = state.place {
      Text(place).font(.system(size: 12)).foregroundStyle(.white.opacity(0.5)).lineLimit(1).padding(.leading, 7)
        .help("The dictation began here: \(place)")
    }
  }

  private var cancelKeys: [String] {
    let own = isDictation ? Shortcut.caps(state.cancelShortcut) : []
    return own.isEmpty ? ["esc"] : own
  }

  @ViewBuilder private var actions: some View {
    if isAsking {
      Action(title: "Discard", color: Color(red: 1, green: 0.45, blue: 0.4), strength: 0.9) { model.discard() }
      Action(title: isDictation ? "Keep talking" : "Keep recording", keys: cancelKeys) { model.cancel() }
    } else if isChoosing {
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
      if state.phase == .failed && state.offersModels { modelOffers }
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
        if isChosen { Image(systemName: "checkmark").font(.system(size: 12, weight: .semibold)).foregroundStyle(Color.chosen) }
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

/// What the big window can start
private struct Offer: View {
  let title: String
  let icon: String
  let keys: [String]
  let action: () -> Void
  @State private var isHovered = false

  var body: some View {
    Button(action: action) {
      VStack(spacing: 7) {
        Label(title, systemImage: icon).font(.system(size: 13)).foregroundStyle(.white.opacity(0.9))
        if !keys.isEmpty {
          HStack(spacing: 4) { ForEach(keys, id: \.self) { Keycap(text: $0) } }
        }
      }
      .frame(maxWidth: .infinity, maxHeight: .infinity)
      .background(.white.opacity(isHovered ? 0.1 : 0.04), in: RoundedRectangle(cornerRadius: 17, style: .continuous))
      .contentShape(Rectangle())
    }
    .buttonStyle(.plain)
    .accessibilityLabel(title)
    .onPointer { inside in withAnimation(.easeOut(duration: 0.1)) { isHovered = inside } }
  }
}

/// Opens the list with this value
private struct Chooser: View {
  let value: String
  let name: String
  let action: () -> Void
  @State private var isHovered = false

  var body: some View {
    Button(action: action) {
      HStack(spacing: 5) {
        Text(value).font(.system(size: 13)).lineLimit(1)
        Image(systemName: "chevron.up.chevron.down").font(.system(size: 9, weight: .medium))
      }
      .foregroundStyle(.white.opacity(isHovered ? 0.95 : 0.6))
      .padding(.leading, 12)
      .frame(height: 36)
      .contentShape(Rectangle())
    }
    .buttonStyle(.plain)
    .help("\(name): \(value)")
    .accessibilityLabel(name)
    .accessibilityValue(value)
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
