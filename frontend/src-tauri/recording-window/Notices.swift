// What a dictation has to tell when the user wants no window: macOS shows it.
import AppKit
import UserNotifications

final class Notices: NSObject, UNUserNotificationCenterDelegate {
  static let shared = Notices()
  /// The next one takes the place of the last one, but not of one about the same dictation, which can say that a text was
  /// only copied
  private static let name = "dictation", nextName = "dictation-next"
  private static let opens = "opens"

  /// Asking for it ends a program that is not in a bundle, as in development
  private var center: UNUserNotificationCenter? { Bundle.main.bundleURL.pathExtension == "app" ? .current() : nil }

  /// macOS asks the user, but only the first time.
  func ask() {
    center?.requestAuthorization(options: [.alert]) { _, _ in }
  }

  /// `opens` is what a click asks for, `isNext`: it follows another one without a dictation between them. If macOS will not show it, `onRefusal` is called: nobody may miss that a text was
  /// only copied.
  func show(_ title: String, _ message: String, opens: String, isNext: Bool, onRefusal: @escaping () -> Void) {
    let refuse = { DispatchQueue.main.async(execute: onRefusal) }
    guard let center else { return refuse() }
    center.delegate = self
    center.getNotificationSettings { [weak self] settings in
      guard settings.authorizationStatus == .authorized, settings.alertSetting == .enabled, settings.alertStyle != .none else {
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

  /// Also while Meetily itself is in front
  func userNotificationCenter(
    _ center: UNUserNotificationCenter, willPresent notification: UNNotification,
    withCompletionHandler show: @escaping (UNNotificationPresentationOptions) -> Void
  ) { show([.banner, .list]) }

  func userNotificationCenter(
    _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse, withCompletionHandler done: @escaping () -> Void
  ) {
    let request = response.notification.request.content.userInfo[Self.opens] as? String
    DispatchQueue.main.async {
      if response.actionIdentifier == UNNotificationDefaultActionIdentifier, let request { Controller.shared.model.send(request) }
      done()
    }
  }
}
