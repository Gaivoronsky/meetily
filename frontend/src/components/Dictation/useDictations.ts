import { useCallback, useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { Dictation } from '@/lib/dictation';

const PAGE = 30;

/** The history of dictations, newest first. Follows new dictations and the search. */
export function useDictations(query: string) {
  const [dictations, setDictations] = useState<Dictation[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [hasMore, setHasMore] = useState(false);
  const [limit, setLimit] = useState(PAGE);
  /** Percent of what is being written, by ID */
  const [progress, setProgress] = useState<Record<string, number | undefined>>({});
  const request = useRef(0);

  const reload = useCallback(async () => {
    const current = ++request.current;
    try {
      const found = await invoke<Dictation[]>('list_dictations', { query, limit: limit + 1, offset: 0 });
      if (current !== request.current) return;
      setDictations(found.slice(0, limit));
      setHasMore(found.length > limit);
      setError(null);
    } catch (reason) {
      if (current === request.current) setError(String(reason));
    }
  }, [query, limit]);

  useEffect(() => {
    void reload();
    const listening = listen('dictations-changed', () => reload());
    return () => { void listening.then((stop) => stop()); };
  }, [reload]);

  useEffect(() => {
    const listening = listen<{ id: string; percent: number | null }>('dictation-progress', ({ payload: { id, percent } }) => {
      setProgress((last) => ({ ...last, [id]: percent ?? undefined }));
    });
    return () => { void listening.then((stop) => stop()); };
  }, []);

  return {
    dictations, error, reload, progress,
    /** Null if everything is shown */
    showMore: hasMore ? () => setLimit((shown) => shown + PAGE) : null,
  };
}
