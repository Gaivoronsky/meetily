import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { firstMatches, type TranscriptMatch } from './search';

const TYPING_PAUSE_MS = 200;

interface Answer {
  /** What `matches` are for. Empty while nothing has been searched */
  query: string;
  /** Text around the first match, by the id of the meeting */
  matches: Map<string, string>;
  error: string | null;
}

const NOTHING: Answer = { query: '', matches: new Map(), error: null };

/**
 * Searches the transcripts after a pause in typing. The last answer stays until the next one comes.
 * `isReady` is false while a search that was open before, on the last visit of the page, has no answer yet.
 */
export function useMeetingSearch(text: string): Answer & { isSearching: boolean; isReady: boolean } {
  const query = text.trim();
  const [answer, setAnswer] = useState<Answer | null>(query ? null : NOTHING);

  useEffect(() => {
    if (!query) {
      setAnswer(NOTHING);
      return;
    }
    let isCurrent = true;
    const timer = setTimeout(() => {
      invoke<TranscriptMatch[]>('api_search_transcripts', { query })
        .then((found) => { if (isCurrent) setAnswer({ query, matches: firstMatches(found), error: null }); })
        .catch((reason) => { if (isCurrent) setAnswer({ query, matches: NOTHING.matches, error: String(reason) }); });
    }, TYPING_PAUSE_MS);
    return () => {
      isCurrent = false;
      clearTimeout(timer);
    };
  }, [query]);

  const last = answer ?? NOTHING;
  return { ...last, isSearching: query !== last.query, isReady: answer !== null };
}
