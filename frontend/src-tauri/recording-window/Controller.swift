import AppKit
import Carbon.HIToolbox
import Combine
import SwiftUI

/// Which windows are on the screen
final class Stage: ObservableObject {
  @Published var isClassicShown = false
  @Published var isMiniShown = false
  /// What a window showed when its recording ended. It fades with that, and not with an empty state. It keeps it while it is
  /// away: otherwise the next recording would begin with the buttons of the empty state. Its wave stands still then.
  @Published var classicFarewell: WindowState?
  /// The question to discard was open then
  var wasAsking = false
  @Published var miniFarewell: WindowState?
  /// One window takes the place of the other: its content comes a moment later, out of a blur
  @Published var isContentHidden = false
  /// Where the pill sticks. It grows away from there.
  @Published var miniEdge = Place(x: 0.5, y: 1)
}

/// Over all programs, also full-screen ones, and never active.
class FloatingPanel: NSPanel {
  static let didShowOrHide = Notification.Name("RecordingWindowDidShowOrHide")

  /// False as soon as it begins to fade
  var isShown = false {
    didSet { NotificationCenter.default.post(name: Self.didShowOrHide, object: self) }
  }

  init(size: CGSize, level: NSWindow.Level, title: String) {
    super.init(contentRect: CGRect(origin: .zero, size: size), styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
    self.level = level
    self.title = title
    collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary, .ignoresCycle]
    isReleasedWhenClosed = false
    hidesOnDeactivate = false
    // Otherwise there are none while another program is in front, which is always
    allowsToolTipsWhenApplicationIsInactive = true
    // Closing the main window hides the app; this window stays
    canHide = false
    isOpaque = false
    backgroundColor = .clear
    hasShadow = true
    // See sendEvent
    isMovable = false
    animationBehavior = .none
    // Dark in every theme, as the rest of the app
    appearance = NSAppearance(named: .darkAqua)
  }

  /// After it has faded. What moves in it stops then, see WaveView.
  override func orderOut(_ sender: Any?) {
    super.orderOut(sender)
    NotificationCenter.default.post(name: Self.didShowOrHide, object: self)
  }

  override var canBecomeKey: Bool { false }
  override var canBecomeMain: Bool { false }
  /// Called when the user has dropped the window
  var onDrop: () -> Void = {}
  /// The menu, if the window has one
  var onMenu: ((NSEvent) -> Void)?
  private var isMenuClick = false
  private var grip: (mouse: CGPoint, origin: CGPoint)?
  private(set) var isDragged = false

  /// The window can be dragged from everywhere, also from its buttons. SwiftUI takes the mouse for itself,
  /// so isMovableByWindowBackground has no effect.
  override func sendEvent(_ event: NSEvent) {
    let mouse = event.cgEvent?.unflippedLocation ?? NSEvent.mouseLocation
    switch event.type {
    case .rightMouseDown where onMenu != nil:
      onMenu?(event)
      return
    case .leftMouseDown where onMenu != nil && event.modifierFlags.contains(.control):
      isMenuClick = true
      onMenu?(event)
      return
    case .leftMouseDown:
      isMenuClick = false
      grip = (mouse, frame.origin)
      isDragged = false
    case .leftMouseDragged where isMenuClick, .leftMouseUp where isMenuClick:
      return
    case .leftMouseDragged:
      guard let grip else { break }
      let way = CGVector(dx: mouse.x - grip.mouse.x, dy: mouse.y - grip.mouse.y)
      if !isDragged {
        guard hypot(way.dx, way.dy) > 4 else { return }
        isDragged = true
        letGo(event)
      }
      setFrameOrigin(CGPoint(x: grip.origin.x + way.dx, y: grip.origin.y + way.dy))
      return
    case .leftMouseUp:
      grip = nil
      if isDragged {
        isDragged = false
        onDrop()
        // The pointer is looked for again, see Pointer
        return NotificationCenter.default.post(name: NSWindow.didMoveNotification, object: self)
      }
    default: break
    }
    super.sendEvent(event)
  }

  /// The pressed button must not act after a drag: for it, the mouse goes up far away.
  private func letGo(_ event: NSEvent) {
    guard
      let up = NSEvent.mouseEvent(
        with: .leftMouseUp, location: CGPoint(x: -10000, y: -10000), modifierFlags: [], timestamp: event.timestamp,
        windowNumber: windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 0)
    else { return }
    super.sendEvent(up)
  }

  // Part of the empty frame may be outside the screen
  override func constrainFrameRect(_ frame: NSRect, to screen: NSScreen?) -> NSRect { frame }
}

/// Reacts to the first click, although the window is not active
final class Host<Content: View>: NSHostingView<Content> {
  override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
}

enum ClassicPanel {
  /// Room for the list of templates above
  static let size = CGSize(width: 490, height: 620)
  static let bottom = 30.0
}

enum MiniPanel {
  static let size = CGSize(width: 240, height: 140)
  static let margin = 20.0

  /// The pill in its window: at the side of the edge it sticks to
  static func pill(_ size: CGSize, at edge: Place) -> CGRect {
    CGRect(
      x: margin + edge.x * (Self.size.width - 2 * margin - size.width),
      y: margin + edge.y * (Self.size.height - 2 * margin - size.height), width: size.width, height: size.height)
  }
}

final class Controller {
  static let shared = Controller()

  let model = Model()
  private let stage = Stage()
  private var classic: FloatingPanel?
  private var mini: FloatingPanel?
  private var toggleKey: HotKey?
  private var toggleShortcut: String?
  private struct Combination: Equatable {
    let key: UInt32
    let modifiers: UInt32
  }
  private var escapes: [Combination] = []
  private var escapeKeys: [HotKey] = []
  private var listKeys: [HotKey] = []
  private var shrinkKey: HotKey?
  private var watching: Set<AnyCancellable> = []
  /// The user closed the window of this recording, or opened it without one
  private var closed: Set<Kind> = []
  private var isClosed: Bool {
    get { closed.contains(model.state.kind) }
    set { if newValue { closed.insert(model.state.kind) } else { closed.remove(model.state.kind) } }
  }
  /// Where it was when it made room for the main window. It comes back to that screen, and not to that of the pointer.
  private var leftFrom: CGPoint?
  private var isMenuOpen = false
  /// Before the last state arrived
  private var wasAsking = false
  private var isOpenIdle = false
  /// Rust has told the first state
  private var isKnown = false
  /// macOS does not show the notice of a dictation, so the window has to, whatever its style is
  private var isNoticeRefused = false
  private var shadowTimer: Timer?
  /// Where the big window goes back to after its list of templates or a long text
  private var homeOrigin: CGPoint?
  /// See ClassicView.upperHeight
  private var upperHeight = ClassicView.lowest
  /// For clicks outside of the big window: in other programs, and in Tandem itself
  private var clickMonitors: [Any] = []

  private init() {
    model.$isPointerInside.removeDuplicates().sink { [weak self] in
      self?.takeEscape($0)
      self?.takeShrinkKey($0)
    }.store(in: &watching)
    model.$isChoosingTemplate.removeDuplicates().dropFirst().sink { [weak self] isOpen in
      self?.model.markedTemplate = nil
      self?.makeRoom(isChoosing: isOpen)
      // An open list has kept the window here
      DispatchQueue.main.async { self?.refresh() }
    }.store(in: &watching)
    model.$isChoosingTemplate.combineLatest(model.$isPointerInside).map { $0 && $1 }.removeDuplicates()
      .sink { [weak self] in self?.takeListKeys($0) }.store(in: &watching)
    NotificationCenter.default.publisher(for: NSApplication.didChangeScreenParametersNotification)
      .sink { [weak self] _ in self?.placeAgain() }.store(in: &watching)
    // Command-M, or the yellow button. Only the main window can go into the Dock.
    NotificationCenter.default.publisher(for: NSWindow.willMiniaturizeNotification)
      .sink { [weak self] _ in self?.model.send("minimized") }.store(in: &watching)
    // The question needs the big window
    model.$isAskingToDiscard.removeDuplicates().dropFirst().sink { [weak self] _ in
      DispatchQueue.main.async { self?.refresh() }
    }.store(in: &watching)
  }

  func apply(_ state: WindowState) {
    var last = model.state
    last.elapsed = model.elapsed
    wasAsking = model.isAskingToDiscard
    if state.meeting != last.meeting { closed.remove(.meeting) }
    if state.phase != last.phase {
      let isNewDictation = state.kind == .dictation && last.kind != .dictation
      // The end of a dictation does not bring back the window of a meeting
      if state.phase == .starting || isNewDictation || last.phase == .idle && last.kind == state.kind { closed.remove(state.kind) }
      if state.phase != .idle { isOpenIdle = false }
    }
    model.apply(state)
    follow(last)
    if state.meetingShortcut != toggleShortcut {
      toggleShortcut = state.meetingShortcut
      toggleKey = nil
      listenToToggle()
      listenToMissingKeys()
    }
    refresh(from: last)
  }

  /// Also when dictation has got other keys: it can have had these, and macOS gives them to a program only once.
  func listenToToggle() {
    guard toggleKey == nil, let shortcut = toggleShortcut.flatMap(Shortcut.init) else { return }
    toggleKey = HotKey(key: shortcut.key, modifiers: shortcut.modifiers) { Controller.shared.toggle() }
    if toggleKey == nil { NSLog("Recording window: macOS refused the shortcut %@", toggleShortcut ?? "") }
  }

  /// With the style None the notices of a dictation go to macOS.
  private func follow(_ last: WindowState) {
    let state = model.state
    if state.style == .none && last.style != .none && isKnown { Notices.shared.ask() }
    isKnown = true
    if state.kind == .dictation && state.phase == .starting && last.phase != .starting && state.style == .none { Notices.shared.clear() }
    let isSame = last.isNotice && last.style == state.style && last.title == state.title && last.message == state.message
    if !state.isNotice || !isSame { isNoticeRefused = false }
    guard state.style == .none && state.isNotice && !isSame else { return }
    let opens = state.offersModels ? "openModels" : "openDictations"
    Notices.shared.show(state.title ?? "Dictation", state.message ?? "", opens: opens, isNext: last.isNotice) { [weak self] in
      guard let self, self.model.state.isNotice else { return }
      self.isNoticeRefused = true
      self.refresh()
    }
  }

  func refresh(from last: WindowState? = nil) {
    let state = model.state
    let isActive = state.phase != .idle
    let isToldByMac = state.style == .none && state.isNotice && !isNoticeRefused
    // What needs words needs the big window
    let needsWords = state.phase == .failed && !isToldByMac || model.isAskingToDiscard || state.choosing != nil
    // Without a window nobody would know that the text was only copied
    let hasNoOtherWindow = state.style == .mini || state.kind == .dictation
    // What the user has opened here is finished here
    let isAway = state.makesRoom && !model.isAskingToDiscard && !model.isChoosingTemplate
    let wantsClassic = isActive ? !isAway && !isClosed && (state.style == .classic || needsWords && hasNoOtherWindow) : isOpenIdle
    let wantsMini = !wantsClassic && (isActive ? !isAway && !isClosed && state.style == .mini : state.keepOnScreen && state.style != .none)
    takeEscape(model.isPointerInside)
    let isExchange = wantsClassic && stage.isMiniShown || wantsMini && stage.isClassicShown
    let farewell = isActive && !isAway ? nil : last
    if isAway { leftFrom = shownAt ?? leftFrom }
    if wantsClassic { showClassic() } else { hideClassic(farewell) }
    // The pill goes as it was. It does not show the recording that the big window begins to show.
    if wantsMini { showMini() } else { hideMini(last) }
    if !isAway { leftFrom = nil }
    makeRoom(isChoosing: model.isChoosingTemplate)
    watchClicks()
    takeShrinkKey()
    if isExchange && !isMotionReduced {
      stage.isContentHidden = true
      DispatchQueue.main.async { withAnimation(.easeOut(duration: 0.18).delay(0.2)) { self.stage.isContentHidden = false } }
    }
  }

  /// Esc belongs to the other programs, unless the pointer is here and there is something to end. A dictation
  /// is short, and its keys are pressed in the other program, so there Esc works everywhere.
  private func takeEscape(_ isPointerInside: Bool) {
    let state = model.state
    let isDictating = state.kind == .dictation && (state.phase.isRunning || state.phase == .starting)
    let isNeeded = !isMenuOpen && (isDictating || state.choosing != nil || isPointerInside && (state.phase != .idle || isOpenIdle))
    // The keys of the dictation may still be held. Not Option and Command together: that is Force Quit.
    var wanted: [Combination] = []
    if isNeeded && !isDictating && state.choosing == nil { wanted = [Combination(key: 53, modifiers: 0)] }
    if isNeeded && (isDictating || state.choosing != nil), let cancel = state.cancelShortcut.flatMap(Shortcut.init) {
      wanted = [Combination(key: cancel.key, modifiers: cancel.modifiers)]
      if cancel.modifiers == 0 {
        wanted += [optionKey, cmdKey, controlKey, shiftKey, optionKey | shiftKey, optionKey | controlKey].map { Combination(key: cancel.key, modifiers: UInt32($0)) }
      }
    }
    // Over the window Esc always works
    if isNeeded && isPointerInside && !wanted.contains(where: { $0.key == 53 }) { wanted.append(Combination(key: 53, modifiers: 0)) }
    if wanted == escapes { return }
    escapes = wanted
    escapeKeys = []
    escapeKeys = wanted.compactMap { HotKey(key: $0.key, modifiers: $0.modifiers) { Controller.shared.escape() } }
  }

  /// Arrows, Return and numbers belong to the list that a click has opened, but only with the pointer over it, like Esc:
  /// otherwise they would be missing where the user types. With held keys it is Rust that listens and chooses.
  private func takeListKeys(_ isWanted: Bool) {
    listKeys = []
    guard isWanted, model.state.choosing == nil else { return }
    let actions: [(Int, () -> Void)] = [
      (kVK_DownArrow, { [model] in model.mark(1) }), (kVK_UpArrow, { [model] in model.mark(-1) }), (kVK_Return, { [model] in model.chooseMarked() }),
    ]
    let digits = [kVK_ANSI_1, kVK_ANSI_2, kVK_ANSI_3, kVK_ANSI_4, kVK_ANSI_5, kVK_ANSI_6, kVK_ANSI_7, kVK_ANSI_8, kVK_ANSI_9]
    let numbers = digits.enumerated().map { index, key in (key, { [model] in model.chooseMarked(index) }) }
    listKeys = (actions + numbers).compactMap { HotKey(key: UInt32($0.0), action: $0.1) }
  }

  /// Command+M makes the big window small. Everywhere else it belongs to the program in front, as Esc does.
  private func takeShrinkKey(_ isPointerInside: Bool? = nil) {
    let isWanted = (isPointerInside ?? model.isPointerInside) && stage.isClassicShown && model.canShrink
    if isWanted == (shrinkKey != nil) { return }
    shrinkKey = isWanted ? HotKey(key: UInt32(kVK_ANSI_M), modifiers: UInt32(cmdKey)) { Controller.shared.shrink() } : nil
  }

  private func escape() {
    if model.state.phase == .processing || model.state.phase == .idle { close() } else { model.cancel() }
  }

  /// The shortcut
  private func toggle() {
    if model.state.phase == .processing && isClosed {
      // It says that the next recording waits
      isClosed = false
      refresh()
    }
    model.toggle()
  }

  /// Only the window: the recording is saved all the same
  func close() {
    if model.isChoosingTemplate { return model.cancel() }
    isClosed = true
    isOpenIdle = false
    refresh()
  }

  func openIdle() {
    isOpenIdle = true
    refresh()
  }

  /// In the big window without a recording. What starts there stays as big, also if the next ones are small again.
  func start(_ type: String) {
    if model.state.style != .classic { model.send("size", ["value": Style.classic.rawValue]) }
    model.send(type)
  }

  /// A click somewhere else closes what only waits for a choice: an open list, and the big window without a recording.
  /// Not a list whose keys are held, and nothing that records or has a text.
  private func watchClicks() {
    let isWanted = stage.isClassicShown && (isOpenIdle || model.isChoosingTemplate && model.state.choosing == nil)
    guard isWanted == clickMonitors.isEmpty else { return }
    clickMonitors.forEach(NSEvent.removeMonitor)
    clickMonitors = []
    guard isWanted else { return }
    let clicks: NSEvent.EventTypeMask = [.leftMouseDown, .rightMouseDown]
    let other = NSEvent.addGlobalMonitorForEvents(matching: clicks) { [weak self] in self?.clickedElsewhere($0) }
    let own = NSEvent.addLocalMonitorForEvents(matching: clicks) { [weak self] event in
      if event.window !== self?.classic { self?.clickedElsewhere(event) }
      return event
    }
    clickMonitors = [other, own].compactMap { $0 }
  }

  private func clickedElsewhere(_ event: NSEvent) {
    // The first click of a double one on the pill has opened what the second would close
    guard event.clickCount < 2 else { return }
    if model.isChoosingTemplate { model.cancel() }
    if isOpenIdle { close() }
  }

  // MARK: Classic

  private func showClassic() {
    guard !stage.isClassicShown else { return }
    let panel = classic ?? makeClassic()
    classic = panel
    if let screen = leftFrom.flatMap({ screen(of: $0) }) ?? screen() { place(panel, on: screen) }
    fadeIn(panel)
    stage.classicFarewell = nil
    stage.isClassicShown = true
  }

  private func hideClassic(_ farewell: WindowState?) {
    guard stage.isClassicShown else { return }
    stage.wasAsking = wasAsking
    stage.classicFarewell = farewell
    stage.isClassicShown = false
    classic?.isShown = false
    model.isChoosingTemplate = false
    fadeOut(classic) { !self.stage.isClassicShown }
  }

  private func makeClassic() -> FloatingPanel {
    let panel = FloatingPanel(size: ClassicPanel.size, level: .statusBar, title: "Tandem recording")
    let view = ClassicView(model: model, stage: stage)
      .padding(.bottom, ClassicPanel.bottom)
      .frame(width: ClassicPanel.size.width, height: ClassicPanel.size.height, alignment: .bottom)
    panel.contentView = Host(rootView: view)
    panel.onDrop = { [weak self, unowned panel] in self?.dropped(panel) }
    return panel
  }

  // MARK: Mini

  private func showMini() {
    guard !stage.isMiniShown else { return }
    let panel = mini ?? makeMini()
    mini = panel
    if let screen = leftFrom.flatMap({ screen(of: $0) }) ?? screen() {
      snap(panel, to: nearest(model.state.miniPosition ?? Place(x: 0.5, y: 1)), on: screen, animated: false)
    }
    fadeIn(panel)
    stage.miniFarewell = nil
    stage.isMiniShown = true
  }

  private func hideMini(_ farewell: WindowState?) {
    guard stage.isMiniShown else { return }
    stage.miniFarewell = farewell
    stage.isMiniShown = false
    mini?.isShown = false
    fadeOut(mini) { !self.stage.isMiniShown }
  }

  private func makeMini() -> FloatingPanel {
    let panel = FloatingPanel(size: MiniPanel.size, level: .popUpMenu, title: "Tandem recording, small")
    panel.level = .statusBar
    let host = Host(rootView: MiniView(model: model, stage: stage).frame(width: MiniPanel.size.width, height: MiniPanel.size.height))
    panel.contentView = host
    panel.onMenu = { [weak self, unowned host] event in self?.showMenu(event, host) }
    panel.onDrop = { [weak self, unowned panel] in self?.dropped(panel) }
    return panel
  }

  private func showMenu(_ event: NSEvent, _ view: NSView) {
    let menu = NSMenu()
    func item(_ title: String, _ action: @escaping () -> Void) { menu.addItem(MenuItem(title, action)) }
    let model = self.model
    let kind = model.state.kind
    // The dictation can end while the menu is open, and then this must not reach the meeting behind it
    func control(_ title: String, _ action: @escaping () -> Void) { item(title) { if model.state.kind == kind { action() } } }
    item("Expand Window") { Controller.shared.expand() }
    // The pill only shows a sign for this
    if model.state.offersModels { control("Choose a Voice Model...") { model.send("openModels") } }
    if model.isRunning {
      menu.addItem(.separator())
      // A dictation has no pause
      if kind == .meeting {
        control(model.state.phase == .paused ? "Resume" : "Pause") { model.send(model.state.phase == .paused ? "resume" : "pause") }
      }
      control("Stop") { model.send("stop") }
      control(kind == .meeting ? "Cancel Recording..." : "Cancel Dictation...") { model.cancel() }
    }
    menu.addItem(.separator())
    item("Open Settings...") { model.send("openSettings") }
    item("Open Dictations...") { model.send("openDictations") }
    item("Open Meetings...") { model.send("openMeetings") }
    // Esc closes the menu now. This returns when it is closed.
    isMenuOpen = true
    takeEscape(false)
    NSMenu.popUpContextMenu(menu, with: event, for: view)
    isMenuOpen = false
    takeEscape(model.isPointerInside)
  }

  func shrink() {
    model.state.style = .mini
    model.send("style", ["value": "mini"])
    refresh()
  }

  func expand() {
    guard model.state.phase != .idle else { return openIdle() }
    model.state.style = .classic
    model.send("style", ["value": "classic"])
    refresh()
  }

  // MARK: Places

  /// Where the user is, as for the offers to record a call
  private func screen() -> NSScreen? {
    NSScreen.screens.first { NSMouseInRect(NSEvent.mouseLocation, $0.frame, false) } ?? NSScreen.main
  }

  /// The screen where the user sees a window. NSWindow.screen also counts the large empty part above the big one.
  private func screen(of point: CGPoint) -> NSScreen? { NSScreen.screens.first { NSMouseInRect(point, $0.frame, false) } }

  /// The middle of the window that is on the screen
  private var shownAt: CGPoint? {
    if stage.isClassicShown, let classic { return classicCenter(classic.frame.origin) }
    if stage.isMiniShown, let mini { return CGPoint(x: mini.frame.midX, y: mini.frame.midY) }
    return nil
  }

  private func classicCenter(_ origin: CGPoint) -> CGPoint {
    CGPoint(x: origin.x + ClassicPanel.size.width / 2, y: origin.y + ClassicPanel.bottom + ClassicView.size.height / 2)
  }

  private func classicOrigin(_ center: CGPoint) -> CGPoint {
    CGPoint(x: center.x - ClassicPanel.size.width / 2, y: center.y - ClassicPanel.bottom - ClassicView.size.height / 2)
  }

  /// The nearest place where nothing of the big window is over the edge
  static func inside(_ center: CGPoint, _ area: CGRect) -> CGPoint {
    let space = area.insetBy(dx: ClassicView.size.width / 2 + 8, dy: ClassicView.size.height / 2 + 8)
    return CGPoint(x: min(max(center.x, space.minX), space.maxX), y: min(max(center.y, space.minY), space.maxY))
  }

  /// A display came or went, or the Dock moved.
  private func placeAgain() {
    if stage.isClassicShown, let classic, let screen = screen(of: classicCenter(classic.frame.origin)) ?? screen() {
      place(classic, on: screen)
      makeRoom(isChoosing: model.isChoosingTemplate)
    }
    if stage.isMiniShown, let mini, let screen = screen(of: CGPoint(x: mini.frame.midX, y: mini.frame.midY)) ?? screen() { snap(mini, to: stage.miniEdge, on: screen, animated: false) }
  }

  /// The big window, at its remembered place or low in the middle
  private func place(_ panel: NSPanel, on screen: NSScreen) {
    let place = model.state.classicPosition ?? Place(x: 0.5, y: 0), area = screen.visibleFrame
    let y = place.y == 0 ? area.minY + 60 + ClassicView.size.height / 2 : area.minY + place.y * area.height
    panel.setFrameOrigin(classicOrigin(Self.inside(CGPoint(x: area.minX + place.x * area.width, y: y), area)))
    homeOrigin = nil
    upperHeight = ClassicView.lowest
  }

  /// A list or a long text makes the window higher. Near the top of the screen it goes down for that, and back later.
  private func makeRoom(isChoosing: Bool) {
    guard let classic, stage.isClassicShown else { return }
    let height = ClassicView.upperHeight(model.state, rows: isChoosing ? model.list.count : nil)
    // Every new state comes here, also while the user drags the window
    guard height != upperHeight else { return }
    upperHeight = height
    followShadow()
    // The last way back may not be over yet
    let home = homeOrigin ?? classic.frame.origin
    let origin = withRoom(home)
    guard origin != classic.frame.origin else { return }
    homeOrigin = home
    move(classic, to: origin, seconds: 0.25, CAMediaTimingFunction(name: .easeOut)) { [weak self] in
      if self?.upperHeight == ClassicView.lowest { self?.homeOrigin = nil }
    }
  }

  /// `home`, or lower if the upper part needs it
  private func withRoom(_ home: CGPoint) -> CGPoint {
    guard upperHeight > ClassicView.lowest, let area = screen(of: classicCenter(home))?.visibleFrame else { return home }
    let top = home.y + ClassicPanel.bottom + ClassicView.size.height - ClassicView.lowest + upperHeight
    return CGPoint(x: home.x, y: home.y - max(0, top + 8 - area.maxY))
  }

  private func move(_ panel: NSPanel, to origin: CGPoint, seconds: Double, _ curve: CAMediaTimingFunction, then: @escaping () -> Void = {}) {
    let frame = CGRect(origin: origin, size: panel.frame.size)
    guard !isMotionReduced else {
      panel.setFrame(frame, display: true)
      return then()
    }
    NSAnimationContext.runAnimationGroup { context in
      context.duration = seconds
      context.timingFunction = curve
      panel.animator().setFrame(frame, display: true)
    } completionHandler: { then() }
  }

  private static let edges: [Place] = [0, 0.5, 1].flatMap { x in [0, 0.5, 1].map { y in Place(x: x, y: y) } }.filter { $0 != Place(x: 0.5, y: 0.5) }

  private func nearest(_ place: Place) -> Place {
    // A screen is wider than high
    Self.edges.min { hypot(($0.x - place.x) * 1.6, $0.y - place.y) < hypot(($1.x - place.x) * 1.6, $1.y - place.y) }!
  }

  private func snap(_ panel: NSPanel, to edge: Place, on screen: NSScreen, animated: Bool) {
    let area = screen.visibleFrame, gap = 5.0, inner = MiniPanel.margin
    let size = panel.frame.size
    let x = area.minX - inner + gap + edge.x * (area.width - size.width + 2 * inner - 2 * gap)
    let y = area.minY - inner + gap + edge.y * (area.height - size.height + 2 * inner - 2 * gap)
    stage.miniEdge = edge
    let target = CGPoint(x: x, y: y)
    guard animated else { return panel.setFrame(CGRect(origin: target, size: size), display: true) }
    move(panel, to: target, seconds: 0.35, Self.dropCurve)
  }

  private static let dropCurve = CAMediaTimingFunction(controlPoints: 0.2, 1.2, 0.3, 1)

  private func dropped(_ panel: FloatingPanel) {
    let frame = panel.frame
    // The pill sticks to the screen of the pointer, the big window stays where it is, but not over the edge
    guard let screen = (panel === mini ? nil : screen(of: classicCenter(frame.origin))) ?? screen() else { return }
    let area = screen.visibleFrame
    if panel === mini {
      let size = MiniView.size(isOpen: model.isPointerInside, isIdle: model.state.phase == .idle)
      let pill = MiniPanel.pill(size, at: stage.miniEdge).offsetBy(dx: frame.minX, dy: frame.minY)
      let edge = nearest(Place(x: (pill.midX - area.minX) / area.width, y: (pill.midY - area.minY) / area.height))
      // It has another place in its window now, but must not jump on the screen
      stage.miniEdge = edge
      panel.displayIfNeeded()
      let next = MiniPanel.pill(size, at: edge)
      panel.setFrameOrigin(CGPoint(x: pill.minX - next.minX, y: pill.minY - next.minY))
      followShadow()
      snap(panel, to: edge, on: screen, animated: true)
      model.state.miniPosition = edge
      model.send("position", ["style": "mini", "x": edge.x, "y": edge.y])
    } else {
      let center = Self.inside(classicCenter(frame.origin), area)
      let home = classicOrigin(center), origin = withRoom(home)
      homeOrigin = origin == home ? nil : home
      if hypot(origin.x - frame.minX, origin.y - frame.minY) > 0.5 { move(panel, to: origin, seconds: 0.35, Self.dropCurve) }
      let place = Place(x: (center.x - area.minX) / area.width, y: max(0.001, (center.y - area.minY) / area.height))
      model.state.classicPosition = place
      model.send("position", ["style": "classic", "x": place.x, "y": place.y])
    }
  }

  /// With its shadow, which SwiftUI cannot reach
  private func fadeOut(_ panel: NSPanel?, if isStillHidden: @escaping () -> Bool) {
    guard let panel else { return }
    NSAnimationContext.runAnimationGroup { context in
      context.duration = 0.17
      context.timingFunction = CAMediaTimingFunction(controlPoints: 0.15, 0.6, 0.35, 1)
      panel.animator().alphaValue = 0
    } completionHandler: {
      if isStillHidden() { panel.orderOut(nil) }
    }
  }

  /// Short, because the user speaks already. One that is on its way out comes back from where it is.
  private func fadeIn(_ panel: FloatingPanel) {
    if !panel.isVisible { panel.alphaValue = isMotionReduced ? 1 : 0 }
    panel.orderFrontRegardless()
    NSAnimationContext.runAnimationGroup { context in
      context.duration = isMotionReduced ? 0 : 0.12
      context.timingFunction = CAMediaTimingFunction(name: .easeOut)
      panel.animator().alphaValue = 1
    }
    panel.isShown = true
    followShadow()
  }

  /// macOS computes the shadow once, from what is drawn at that moment. Call it whenever a shape changes.
  func followShadow() {
    shadowTimer?.invalidate()
    let end = Date().addingTimeInterval(0.6)
    shadowTimer = Timer.scheduledTimer(withTimeInterval: 1 / 60, repeats: true) { [weak self] timer in
      self?.classic?.invalidateShadow()
      self?.mini?.invalidateShadow()
      if Date() > end { timer.invalidate() }
    }
  }
}

final class MenuItem: NSMenuItem {
  private let run: () -> Void

  init(_ title: String, _ run: @escaping () -> Void) {
    self.run = run
    super.init(title: title, action: #selector(chosen), keyEquivalent: "")
    target = self
  }

  required init(coder: NSCoder) { fatalError("not used") }

  @objc private func chosen() { run() }
}
