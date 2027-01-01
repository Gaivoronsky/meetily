// The next meetings in the calendars of the Mac. Read only, and only after the user has allowed it.
import AppKit
import EventKit

private let store = EKEventStore()

private struct Meeting: Encodable {
  let id: String
  let title: String
  /// Seconds since 1970
  let start: Double
  let end: Double
  /// Where a link to the call can be
  let texts: [String]
  /// Names, or the address of somebody without a name
  let people: [String]
}

/// Who is invited, also the user, without rooms and who has declined
private func people(_ event: EKEvent) -> [String] {
  let invited = (event.attendees ?? []).filter {
    ![.room, .resource, .group].contains($0.participantType) && $0.participantStatus != .declined
  }
  // Some calendars do not list who has invited the others
  let organizer = invited.isEmpty ? nil : event.organizer
  let isListed = invited.contains { $0.url == organizer?.url }
  return ((isListed ? [] : [organizer].compactMap { $0 }) + invited).compactMap { person in
    if let name = person.name, !name.isEmpty { return name }
    let address = person.url.absoluteString.replacingOccurrences(of: "mailto:", with: "", options: .caseInsensitive)
    return address.contains("@") ? address.removingPercentEncoding : nil
  }
}

/// 0: not asked yet, 1: allowed, 2: denied. With `ask`, macOS shows its question the first time, and this waits for the
/// answer. Not on the main thread.
@_cdecl("calendar_access")
public func calendarAccess(_ ask: Bool) -> Int32 {
  if ask && EKEventStore.authorizationStatus(for: .event) == .notDetermined {
    let answered = DispatchSemaphore(value: 0)
    store.requestFullAccessToEvents { _, _ in answered.signal() }
    answered.wait()
  }
  switch EKEventStore.authorizationStatus(for: .event) {
  case .fullAccess, .authorized: return 1
  case .notDetermined: return 0
  default: return 2
  }
}

/// Tells every time that the Mac has woken up. The clock of a waiting task stands still while it sleeps.
@_cdecl("calendar_on_wake")
public func calendarOnWake(_ woke: @escaping @convention(c) () -> Void) {
  NSWorkspace.shared.notificationCenter.addObserver(forName: NSWorkspace.didWakeNotification, object: nil, queue: nil) { _ in woke() }
}

/// Tells every change in the calendars, also one that comes from another device, and often many in a row. macOS tells it as
/// soon as `store` was used. It is not named here, because it would be made then also while the calendar is off.
@_cdecl("calendar_on_change")
public func calendarOnChange(_ changed: @escaping @convention(c) () -> Void) {
  NotificationCenter.default.addObserver(forName: .EKEventStoreChanged, object: nil, queue: nil) { _ in changed() }
}

/// Meetings that go on now or begin in the next `hours`, as JSON. Not on the main thread.
@_cdecl("calendar_meetings")
public func calendarMeetings(_ hours: Double) -> UnsafeMutablePointer<CChar>? {
  let now = Date()
  let events = store.events(matching: store.predicateForEvents(withStart: now, end: now.addingTimeInterval(hours * 3600), calendars: nil))
  let meetings = events.filter { event in
    let isDeclined = event.attendees?.contains { $0.isCurrentUser && $0.participantStatus == .declined } ?? false
    return !event.isAllDay && event.status != .canceled && !isDeclined
  }.map { event in
    Meeting(
      id: event.calendarItemIdentifier, title: event.title ?? "Meeting", start: event.startDate.timeIntervalSince1970,
      end: event.endDate.timeIntervalSince1970, texts: [event.url?.absoluteString, event.location, event.notes].compactMap { $0 },
      people: people(event))
  }
  return (try? JSONEncoder().encode(meetings)).flatMap { strdup(String(decoding: $0, as: UTF8.self)) }
}
