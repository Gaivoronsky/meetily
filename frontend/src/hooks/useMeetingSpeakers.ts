import { useCallback, useEffect, useRef, useState } from 'react';
import { toast } from 'sonner';
import { usePeople } from '@/hooks/usePeople';
import { useVoiceAnswers } from '@/hooks/useVoiceAnswers';
import { useVoices } from '@/hooks/useVoices';
import { asMessage } from '@/lib/messages';
import { isSameName, PeopleAPI, type Who } from '@/lib/people';
import { CHANGED_MEANWHILE, type MeetingSpeaker, type SeenMeeting, SpeakersAPI } from '@/lib/speakers';
import { errorText } from '@/lib/utils';
import { MOST_SAMPLES, rememberVoice as remember, type Reply, shownAnswer, type Somebody, VoicesAPI } from '@/lib/voices';

/**
 * Speakers of a saved meeting, the people they can be, and what Tandem says about their voices. `transcripts`: the lines that
 * are shown, which can be a part of them. With each other list the speakers are loaded again. What changes them says whether
 * it worked: if not, the user has read why. `hasSummary`: the names can be in a summary, which nobody writes anew.
 */
export function useMeetingSpeakers(
  meetingId: string | undefined,
  transcripts: ReadonlyArray<{ id: string }>,
  onTranscriptsChanged?: () => Promise<void>,
  hasSummary = false
) {
  const [speakers, setSpeakers] = useState<MeetingSpeaker[]>([]);
  /** The same, also between an answer and the next render */
  const latest = useRef(speakers);
  /**
   * The first line that was shown when `speakers` were asked for, see `SeenMeeting`. Not the one of now: right after a search
   * the new lines can be there before the new speakers.
   */
  const seenLine = useRef('');
  const [attempt, setAttempt] = useState(0);
  const { people, reload: reloadPeople, change: changePeople } = usePeople();
  const { answers, areAnswersLoading } = useVoiceAnswers(meetingId, speakers);
  const samples = useVoices();

  const show = useCallback((next: MeetingSpeaker[]) => {
    latest.current = next;
    setSpeakers(next);
  }, []);

  useEffect(() => {
    if (!meetingId) {
      show([]);
      return;
    }
    let current = true;
    const firstLine = transcripts[0]?.id;
    SpeakersAPI.list(meetingId)
      .then((loaded) => {
        if (!current) return;
        show(loaded);
        // While the lines are read again there are none. If the one of before is gone, these speakers are other ones
        if (firstLine) seenLine.current = firstLine;
      })
      .catch((error) => console.error('Failed to load speakers:', error));
    return () => { current = false; };
  }, [meetingId, transcripts, attempt, show]);

  /** After an error: what is shown can be out of date. */
  const lookAgain = useCallback(async (error: unknown) => {
    setAttempt((count) => count + 1);
    if (errorText(error) === CHANGED_MEANWHILE) await onTranscriptsChanged?.();
  }, [onTranscriptsChanged]);

  /** Who the speaker with this key is. `ask` gives the speakers as they are after it. */
  const change = useCallback(async (key: string, ask: (seen: SeenMeeting) => Promise<MeetingSpeaker[]>) => {
    if (!meetingId) return false;
    const before = latest.current;
    const guessed = before.find((one) => one.key === key && shownAnswer(one, answers ?? [])?.state === 'named')?.name;
    try {
      const changed = await ask({ meetingId, lineId: seenLine.current });
      show(changed);
      const keepsName = changed.some((one) => one.key === key && isSameName(one.name ?? '', guessed ?? ''));
      if (hasSummary && guessed && !keepsName) toast.info(`The summary still says ${guessed}`, { description: 'Write it again to change the name there.', duration: 8000 });
      // This person was in the meeting already, and both are one speaker now
      if (changed.length < before.length) await onTranscriptsChanged?.();
      return true;
    } catch (error) {
      toast.error(...asMessage(errorText(error)));
      await lookAgain(error);
      return false;
    } finally {
      // Somebody is new, or whoever was chosen is gone
      reloadPeople();
    }
  }, [meetingId, answers, hasSummary, show, lookAgain, onTranscriptsChanged, reloadPeople]);

  const name = useCallback((key: string, who: Who) => change(key, (seen) => SpeakersAPI.name(seen, key, who)), [change]);

  /** The user says whether Tandem has recognized the right person. */
  const answerVoice = useCallback((key: string, personId: string, reply: Reply) => (
    change(key, (seen) => VoicesAPI.answer(seen, key, personId, reply))
  ), [change]);

  /**
   * The voice of whoever this speaker is since the last answer, or of `person` if two speakers have become one and this key is
   * gone. Nothing for a speaker who is nobody. Nobody waits for it, and it goes on when the page is left.
   */
  const rememberVoice = useCallback((key: string, person?: Somebody) => {
    const speaker = latest.current.find((one) => one.key === key);
    const id = speaker ? speaker.person_id : person?.id;
    // A new name for all meetings is not in the list yet
    const name = person && person.id === id ? person.name : speaker?.name;
    if (meetingId && id && name) void remember(meetingId, { id, name });
  }, [meetingId]);

  /** Not if there is a sample from this meeting: then the new one takes its place */
  const isFull = useCallback((personId: string) => (
    (samples ?? []).filter(({ person_id, meeting_id }) => person_id === personId && meeting_id !== meetingId).length >= MOST_SAMPLES
  ), [samples, meetingId]);

  /** In all meetings. Several speakers of this one can be the same person. */
  const renamePerson = useCallback(async (id: string, newName: string) => {
    const isDone = await changePeople(PeopleAPI.rename(id, newName));
    setAttempt((count) => count + 1);
    return isDone;
  }, [changePeople]);

  const merge = useCallback(async (fromKey: string, intoKey: string) => {
    if (!meetingId) return false;
    try {
      show(await SpeakersAPI.merge({ meetingId, lineId: seenLine.current }, fromKey, intoKey));
      // One of them can have a meeting less now
      reloadPeople();
      await onTranscriptsChanged?.();
      return true;
    } catch (error) {
      toast.error('Could not put the speakers together', { description: errorText(error) });
      await lookAgain(error);
      return false;
    }
  }, [meetingId, show, lookAgain, onTranscriptsChanged, reloadPeople]);

  return { speakers, people, answers, areAnswersLoading, isFull, name, renamePerson, merge, answerVoice, rememberVoice };
}
