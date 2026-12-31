import { useEffect, useState } from 'react';
import { useVoiceChanges } from '@/hooks/useVoices';
import type { MeetingSpeaker } from '@/lib/speakers';
import { type VoiceAnswer, VoicesAPI } from '@/lib/voices';

interface Answers {
  /** Null until they are loaded, and if that has failed: then a name can be one of Tandem, and nobody knows */
  answers: VoiceAnswer[] | null;
  /** For the first time. Later the last ones stay until there are new ones */
  areAnswersLoading: boolean;
}

const LOADING: Answers = { answers: null, areAnswersLoading: true };

/**
 * What Tandem says about the voices of a meeting. Loaded again with every new list of `speakers`, and when voices have
 * changed.
 */
export function useVoiceAnswers(meetingId: string | undefined, speakers: MeetingSpeaker[]): Answers {
  const [answers, setAnswers] = useState(LOADING);
  const changes = useVoiceChanges();

  useEffect(() => {
    if (!meetingId || speakers.length === 0) {
      setAnswers(LOADING);
      return;
    }
    let isCurrent = true;
    VoicesAPI.answers(meetingId)
      .then((loaded) => { if (isCurrent) setAnswers({ answers: loaded, areAnswersLoading: false }); })
      .catch((error) => {
        console.error('Failed to load what Tandem knows about the voices:', error);
        if (isCurrent) setAnswers({ answers: null, areAnswersLoading: false });
      });
    return () => { isCurrent = false; };
  }, [meetingId, speakers, changes]);

  return answers;
}
