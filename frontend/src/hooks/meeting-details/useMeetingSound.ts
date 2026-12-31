import { useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { RecordingStatus, useRecordingState } from '@/contexts/RecordingStateContext';
import { continuedMeeting } from '@/lib/continueMeeting';
import type { TranscriptSegmentData } from '@/types';

/** As many as the wave has lines */
const PEAKS = 56;
/** Not COMPLETED: the page is loaded again only after that */
const AT_REST = [RecordingStatus.IDLE, RecordingStatus.ERROR];

export interface MeetingSound {
  seconds: number;
  /** Null until the recording was listened to, which takes some seconds the first time */
  peaks: number[] | null;
}

/**
 * The recording of a meeting. Null without one, and if its file is gone. Undefined as long as that is not known, and while
 * the meeting is being continued. A sound that is still in parts is put together before the answer comes.
 */
export function useMeetingSound(meetingId: string): MeetingSound | null | undefined {
  const [sound, setSound] = useState<MeetingSound | null>();
  useEffect(() => {
    let isCurrent = true;
    const find = async () => {
      const seconds = await invoke<number | null>('find_meeting_sound', { meetingId });
      if (!isCurrent) return;
      setSound(seconds === null ? null : { seconds, peaks: null });
      if (seconds === null) return;
      const peaks = await invoke<number[]>('get_meeting_peaks', { meetingId, bars: PEAKS });
      if (isCurrent) setSound({ seconds, peaks });
    };
    setSound(undefined);
    find().catch((error) => console.error('The wave of the recording is not known:', error));
    return () => { isCurrent = false; };
  }, [meetingId]);

  const { isRecording, status } = useRecordingState();
  /** Until its new part is joined to it. Then the page is loaded again. */
  const isContinued = useRef(false);
  if (!isRecording && AT_REST.includes(status)) isContinued.current = false;
  else if (continuedMeeting()?.id === meetingId) isContinued.current = true;
  return isContinued.current ? undefined : sound;
}

/** The ID of the line that is heard. Null if it is not loaded yet. */
export function lineAt(segments: TranscriptSegmentData[], second: number, hasMore: boolean): string | null {
  const index = segments.findLastIndex(({ timestamp, hasNoTime }) => !hasNoTime && timestamp <= second);
  const line = segments[index];
  if (!line || (hasMore && index === segments.length - 1 && second > (line.endTime ?? line.timestamp))) return null;
  return line.id;
}
