import { useCallback, useEffect, useState } from 'react';
import { toast } from 'sonner';
import { type MeetingSpeaker, SpeakersAPI } from '@/lib/speakers';

/** Speakers of a saved meeting. `transcripts` reloads them when the transcript changes. */
export function useMeetingSpeakers(
  meetingId: string | undefined,
  transcripts: unknown,
  onTranscriptsChanged?: () => Promise<void>
) {
  const [speakers, setSpeakers] = useState<MeetingSpeaker[]>([]);

  useEffect(() => {
    if (!meetingId) {
      setSpeakers([]);
      return;
    }
    let current = true;
    SpeakersAPI.list(meetingId)
      .then((loaded) => { if (current) setSpeakers(loaded); })
      .catch((error) => console.error('Failed to load speakers:', error));
    return () => { current = false; };
  }, [meetingId, transcripts]);

  const rename = useCallback(async (key: string, name: string) => {
    if (!meetingId) return;
    try {
      setSpeakers(await SpeakersAPI.rename(meetingId, key, name));
    } catch (error) {
      toast.error('Failed to rename the speaker', { description: String(error) });
    }
  }, [meetingId]);

  const merge = useCallback(async (fromKey: string, intoKey: string) => {
    if (!meetingId) return;
    try {
      setSpeakers(await SpeakersAPI.merge(meetingId, fromKey, intoKey));
      await onTranscriptsChanged?.();
    } catch (error) {
      toast.error('Failed to merge the speakers', { description: String(error) });
    }
  }, [meetingId, onTranscriptsChanged]);

  return { speakers, rename, merge };
}
