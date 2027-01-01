// Notifications of macOS: a recording has started or ended, and what a dictation has to tell when the user wants no window.
import AppKit
import UserNotifications

final class Notices: NSObject, UNUserNotificationCenterDelegate {
  static let shared = Notices()
  /// The next one takes the place of the last one, but not of one about the same dictation, which can say that a text was
  /// only copied
  private static let name = "dictation", nextName = "dictation-next"
  private static let opens = "opens"
  /// The end of a recording takes the place of its start, and never that of a dictation
  private static let recording = "recording"
  private var onRecording: () -> Void = {}

  /// Asking for it ends a program that is not in a bundle, as in development
  private var center: UNUserNotificationCenter? { Bundle.main.bundleURL.pathExtension == "app" ? .current() : nil }

  /// `onRecording`: a click on a notification about a recording. It can also be one from before a restart.
  func start(onRecording: @escaping () -> Void) {
    self.onRecording = onRecording
    center?.delegate = self
  }

  /// See `notices_access`
  func access(ask: Bool, answer: @escaping (Int32) -> Void) {
    guard let center else { return answer(0) }
    let look = {
      center.getNotificationSettings { settings in
        switch settings.authorizationStatus {
        case .notDetermined: answer(0)
        case .denied: answer(2)
        default: answer(Self.hasBanners(settings) ? 1 : 2)
        }
      }
    }
    if ask { center.requestAuthorization(options: [.alert]) { _, _ in look() } } else { look() }
  }

  /// The user can allow notifications and turn their banners off. Then nobody sees when one comes.
  private static func hasBanners(_ settings: UNNotificationSettings) -> Bool {
    settings.alertSetting == .enabled && settings.alertStyle != .none
  }

  /// See `notices_show_recording`. Without a sound: the microphone would hear it.
  func showRecording(_ title: String, _ message: String, answer: @escaping (Int32) -> Void) {
    guard let center else { return answer(0) }
    let content = UNMutableNotificationContent()
    content.title = title
    content.body = message
    center.add(UNNotificationRequest(identifier: Self.recording, content: content, trigger: nil)) { error in answer(error == nil ? 1 : 0) }
  }

  func takeBackRecording() {
    center?.removeDeliveredNotifications(withIdentifiers: [Self.recording])
  }

  /// macOS asks the user, but only the first time.
  func ask() {
    center?.requestAuthorization(options: [.alert]) { _, _ in }
  }

  /// `opens` is what a click asks for, `isNext`: it follows another one without a dictation between them. If macOS will not show it, `onRefusal` is called: nobody may miss that a text was
  /// only copied.
  func show(_ title: String, _ message: String, opens: String, isNext: Bool, onRefusal: @escaping () -> Void) {
    let refuse = { DispatchQueue.main.async(execute: onRefusal) }
    guard let center else { return refuse() }
    center.getNotificationSettings { [weak self] settings in
      guard settings.authorizationStatus == .authorized, Self.hasBanners(settings) else {
        if settings.authorizationStatus == .notDetermined { self?.ask() }
        return refuse()
      }
      let content = UNMutableNotificationContent()
      content.title = title
      content.body = message
      content.userInfo = [Self.opens: opens]
      center.add(UNNotificationRequest(identifier: isNext ? Self.nextName : Self.name, content: content, trigger: nil)) { error in
        if let error {
          NSLog("Recording window: macOS shows no notice: %@", error.localizedDescription)
          refuse()
        }
      }
    }
  }

  /// The next dictation has begun: "Press ⌘V" is not true any more.
  func clear() {
    center?.removeDeliveredNotifications(withIdentifiers: [Self.name, Self.nextName])
  }

  /// Also while Tandem itself is in front
  func userNotificationCenter(
    _ center: UNUserNotificationCenter, willPresent notification: UNNotification,
    withCompletionHandler show: @escaping (UNNotificationPresentationOptions) -> Void
  ) { show([.banner, .list]) }

  func userNotificationCenter(
    _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse, withCompletionHandler done: @escaping () -> Void
  ) {
    let isClick = response.actionIdentifier == UNNotificationDefaultActionIdentifier
    let isRecording = response.notification.request.identifier == Self.recording
    let opens = response.notification.request.content.userInfo[Self.opens] as? String
    DispatchQueue.main.async {
      if isClick && isRecording { self.onRecording() } else if isClick, let opens { Controller.shared.model.send(opens) }
      done()
    }
  }
}

// What src/notifications/macos.rs calls. It gets `question` back with the answer, once.

public typealias OnAnswer = @convention(c) (_ question: UnsafeMutableRawPointer?, _ answer: Int32) -> Void

/// On the main thread
@_cdecl("notices_start")
public func noticesStart(_ clicked: @escaping @convention(c) () -> Void) {
  Notices.shared.start { clicked() }
}

/// 0: not asked yet, 1: allowed, 2: denied, or without banners. With `ask`, macOS shows its question the first time, and the
/// answer comes after that of the user.
@_cdecl("notices_access")
public func noticesAccess(_ ask: Bool, _ question: UnsafeMutableRawPointer?, _ answer: @escaping OnAnswer) {
  Notices.shared.access(ask: ask) { answer(question, $0) }
}

/// 1: macOS has taken it, 0: it has not. The name of a meeting can be in `message`, so nothing of this is logged.
@_cdecl("notices_show_recording")
public func noticesShowRecording(
  _ title: UnsafePointer<CChar>, _ message: UnsafePointer<CChar>, _ question: UnsafeMutableRawPointer?, _ answer: @escaping OnAnswer
) {
  Notices.shared.showRecording(String(cString: title), String(cString: message)) { answer(question, $0) }
}

@_cdecl("notices_take_back_recording")
public func noticesTakeBackRecording() { Notices.shared.takeBackRecording() }
