import { useEffect, useRef, useState } from 'react';
import { PeopleAPI, type PersonMeeting } from '@/lib/people';
import { errorText } from '@/lib/utils';

const TYPING_PAUSE_MS = 200;

interface Answer {
  /** What `meetings` are for. Empty for everything */
  query: string;
  meetings: PersonMeeting[];
  error: string | null;
}

/**
 * What a person said, by meeting. The search asks after a pause in typing. The last answer stays until the next one
 * comes, and is null until there is one.
 */
export function usePersonMeetings(id: string, text: string) {
  const query = text.trim();
  const [answer, setAnswer] = useState<Answer | null>(null);
  const [retries, setRetries] = useState(0);
  const isFirst = useRef(true);

  useEffect(() => {
    let isCurrent = true;
    const show = (next: Answer) => { if (isCurrent) setAnswer(next); };
    const timer = setTimeout(() => {
      PeopleAPI.meetings(id, query)
        .then((meetings) => show({ query, meetings, error: null }))
        .catch((reason) => show({ query, meetings: [], error: errorText(reason) }));
    }, isFirst.current ? 0 : TYPING_PAUSE_MS);
    isFirst.current = false;
    return () => {
      isCurrent = false;
      clearTimeout(timer);
    };
  }, [id, query, retries]);

  const retry = () => {
    setAnswer(null);
    setRetries((count) => count + 1);
  };
  return { answer, isSearching: answer !== null && answer.query !== query, retry };
}
