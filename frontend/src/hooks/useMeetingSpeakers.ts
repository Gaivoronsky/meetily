import { useCallback, useEffect, useState } from 'react';
import { toast } from 'sonner';
import { usePeople } from '@/hooks/usePeople';
import { PeopleAPI, type Who } from '@/lib/people';
import { type MeetingSpeaker, SpeakersAPI } from '@/lib/speakers';
import { errorText } from '@/lib/utils';

/**
 * Speakers of a saved meeting, and the people they can be. `transcripts` reloads them when the transcript changes. What
 * changes them says whether it worked: if not, the user has read why.
 */
export function useMeetingSpeakers(
  meetingId: string | undefined,
  transcripts: unknown,
  onTranscriptsChanged?: () => Promise<void>
) {
  const [speakers, setSpeakers] = useState<MeetingSpeaker[]>([]);
  const [attempt, setAttempt] = useState(0);
  const { people, reload: reloadPeople, change: changePeople } = usePeople();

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
  }, [meetingId, transcripts, attempt]);

  const name = useCallback(async (key: string, who: Who) => {
    if (!meetingId) return false;
    try {
      const named = await SpeakersAPI.name(meetingId, key, who);
      setSpeakers(named);
      // This person was in the meeting already, and both are one speaker now
      if (named.length < speakers.length) await onTranscriptsChanged?.();
      return true;
    } catch (error) {
      toast.error(errorText(error));
      return false;
    } finally {
      // Somebody is new, or whoever was chosen is gone
      reloadPeople();
    }
  }, [meetingId, speakers.length, onTranscriptsChanged, reloadPeople]);

  /** In all meetings. Several speakers of this one can be the same person. */
  const renamePerson = useCallback(async (id: string, newName: string) => {
    const isDone = await changePeople(PeopleAPI.rename(id, newName));
    setAttempt((count) => count + 1);
    return isDone;
  }, [changePeople]);

  const merge = useCallback(async (fromKey: string, intoKey: string) => {
    if (!meetingId) return false;
    try {
      setSpeakers(await SpeakersAPI.merge(meetingId, fromKey, intoKey));
      // One of them can have a meeting less now
      reloadPeople();
      await onTranscriptsChanged?.();
      return true;
    } catch (error) {
      toast.error('Failed to merge the speakers', { description: String(error) });
      return false;
    }
  }, [meetingId, onTranscriptsChanged, reloadPeople]);

  return { speakers, people, name, renamePerson, merge };
}
