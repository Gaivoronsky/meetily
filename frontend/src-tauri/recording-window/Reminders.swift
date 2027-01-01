// Puts a task into Reminders. Only after a click of the user, and it reads nothing that is there.
import EventKit

/// The day is like "2027-01-08", or empty. Returns the identifier of the new reminder, an empty text if macOS does not let
/// Tandem into Reminders, and nothing if it fails. The first time macOS asks the user, and this waits for the answer. Not on
/// the main thread.
@_cdecl("reminder_add")
public func reminderAdd(_ title: UnsafePointer<CChar>, _ day: UnsafePointer<CChar>, _ notes: UnsafePointer<CChar>) -> UnsafeMutablePointer<CChar>? {
  // Not kept: macOS would tell it every change in Reminders from then on
  let store = EKEventStore()
  let answered = DispatchSemaphore(value: 0)
  store.requestFullAccessToReminders { _, _ in answered.signal() }
  answered.wait()
  guard EKEventStore.authorizationStatus(for: .reminder) == .fullAccess else { return strdup("") }

  let reminder = EKReminder(eventStore: store)
  reminder.calendar = store.defaultCalendarForNewReminders()
  reminder.title = String(cString: title)
  reminder.notes = String(cString: notes)
  let parts = String(cString: day).split(separator: "-").compactMap { Int($0) }
  if parts.count == 3 {
    // Without an hour it is for the whole day. Another calendar than this one would be an exception.
    reminder.dueDateComponents = DateComponents(calendar: Calendar(identifier: .gregorian), year: parts[0], month: parts[1], day: parts[2])
  }
  do {
    try store.save(reminder, commit: true)
    return strdup(reminder.calendarItemIdentifier)
  } catch {
    NSLog("Reminders does not take a task: %@", error.localizedDescription)
    return nil
  }
}
