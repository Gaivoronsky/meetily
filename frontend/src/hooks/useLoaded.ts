import { useCallback, useEffect, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { errorText } from '@/lib/utils';

/** Another number each time this event comes. `counts` can leave some out, and has to stay the same function */
export function useChanges<T>(event: string, counts?: (payload: T) => boolean): number {
  const [changes, setChanges] = useState(0);
  useEffect(() => {
    const listening = listen<T>(event, (told) => { if (!counts || counts(told.payload)) setChanges((count) => count + 1); });
    listening.catch((error) => console.error(`Failed to follow ${event}:`, error));
    return () => { void listening.then((stop) => stop()).catch(() => {}); };
  }, [event, counts]);
  return changes;
}

interface Loaded<T> {
  /** Null until there is an answer, and after an error */
  found: T | null;
  error: string | null;
}

/**
 * Something that Rust knows, loaded again with another number of `changes`. What was found stays until the next answer, and
 * an older answer that comes late is thrown away. `load` has to stay the same function.
 */
export function useLoaded<T>(load: () => Promise<T>, changes: number) {
  const [loaded, setLoaded] = useState<Loaded<T>>({ found: null, error: null });
  const [retries, setRetries] = useState(0);

  useEffect(() => {
    let isCurrent = true;
    load()
      .then((found) => { if (isCurrent) setLoaded({ found, error: null }); })
      .catch((reason) => {
        console.error('Failed to load something:', reason);
        if (isCurrent) setLoaded({ found: null, error: errorText(reason) });
      });
    return () => { isCurrent = false; };
  }, [load, retries, changes]);

  const reload = useCallback(() => {
    setLoaded({ found: null, error: null });
    setRetries((count) => count + 1);
  }, []);
  /** For what the page knows before the next answer */
  const change = useCallback((next: (found: T) => T) => (
    setLoaded((now) => (now.found === null ? now : { ...now, found: next(now.found) }))
  ), []);
  return { ...loaded, reload, change };
}
