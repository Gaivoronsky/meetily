import { useCallback, useEffect, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { errorText } from '@/lib/utils';
import { type KnownVoice, VoicesAPI } from '@/lib/voices';

/** Another number each time voices have changed, for example in the settings, which open over the page */
export function useVoiceChanges(): number {
  const [changes, setChanges] = useState(0);
  useEffect(() => {
    const listening = listen('voices-changed', () => setChanges((count) => count + 1));
    listening.catch((error) => console.error('Failed to follow the voices:', error));
    return () => { void listening.then((stop) => stop()).catch(() => {}); };
  }, []);
  return changes;
}

interface Loaded<T> {
  /** Null until there is an answer, and after an error */
  found: T | null;
  error: string | null;
}

/**
 * Something about voices, loaded again when they have changed. What was found stays until the next answer, and an older
 * answer that comes late is thrown away. `load` has to stay the same function.
 */
export function useAboutVoices<T>(load: () => Promise<T>) {
  const [loaded, setLoaded] = useState<Loaded<T>>({ found: null, error: null });
  const [retries, setRetries] = useState(0);
  const changes = useVoiceChanges();

  useEffect(() => {
    let isCurrent = true;
    load()
      .then((found) => { if (isCurrent) setLoaded({ found, error: null }); })
      .catch((reason) => {
        console.error('Failed to load something about voices:', reason);
        if (isCurrent) setLoaded({ found: null, error: errorText(reason) });
      });
    return () => { isCurrent = false; };
  }, [load, retries, changes]);

  const reload = useCallback(() => {
    setLoaded({ found: null, error: null });
    setRetries((count) => count + 1);
  }, []);
  return { ...loaded, reload };
}

/** The samples of everybody. Null until they are loaded, and if that has failed: people are there without them too. */
export const useVoices = (): KnownVoice[] | null => useAboutVoices(VoicesAPI.list).found;
