import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';

/** Who was invited to a meeting, as the calendar says. Empty if the user has not switched that on. */
export function useMeetingAttendees(meetingId: string): string[] {
  const [attendees, setAttendees] = useState<string[]>([]);
  useEffect(() => {
    let isCurrent = true;
    setAttendees([]);
    invoke<string[]>('get_meeting_attendees', { meetingId })
      .then((names) => { if (isCurrent) setAttendees(names); })
      .catch((error) => console.error('Failed to load the names from the calendar:', error));
    return () => { isCurrent = false; };
  }, [meetingId]);
  return attendees;
}
