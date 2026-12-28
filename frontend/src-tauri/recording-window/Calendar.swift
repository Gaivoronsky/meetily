// The next meetings in the calendars of the Mac. Read only, and only after the user has allowed it.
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
      end: event.endDate.timeIntervalSince1970, texts: [event.url?.absoluteString, event.location, event.notes].compactMap { $0 })
  }
  return (try? JSONEncoder().encode(meetings)).flatMap { strdup(String(decoding: $0, as: UTF8.self)) }
}
