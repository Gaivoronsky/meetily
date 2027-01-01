import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { toast } from 'sonner';
import { usePlatform } from '@/hooks/usePlatform';

export interface Release {
  version: string;
  /** Markdown from the internet */
  notes: string;
}

export interface Updates {
  /** The one that runs */
  version: string;
  /** Whether Tandem looks once a day. Null until the user has answered */
  looks: boolean | null;
  /** Seconds since 1970, also if it has failed */
  last_look: number | null;
  /** A newer version */
  found: Release | null;
  /** It is in the place of this app already, and comes with the next start */
  is_in_place: boolean;
  /** The user does not want to see it on Home */
  is_put_away: boolean;
  /** The version that runs, if it has just replaced another one */
  installed: Release | null;
}

/**
 * New versions of Tandem, see src-tauri/src/updates. `updates` is undefined until that is known, and null in an app without
 * updates: only those that were made for a release have them, and only on macOS.
 */
export function useUpdates() {
  const isMac = usePlatform() === 'macos';
  const [updates, setUpdates] = useState<Updates | null | undefined>(undefined);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      setUpdates(await invoke<Updates | null>('get_updates'));
      setError(null);
    } catch (error) {
      console.error('Failed to load what is known about updates:', error);
      setError(String(error));
    }
  }, []);

  useEffect(() => {
    if (!isMac) return;
    // Tandem can have looked at any time
    const listening = listen('updates-changed', load);
    void listening.then(load);
    return () => { void listening.then((stop) => stop()); };
  }, [isMac, load]);

  const change = useCallback(async (command: string, args?: Record<string, unknown>) => {
    try {
      await invoke(command, args);
    } catch (error) {
      toast.error('Could not change the setting', { description: String(error) });
    }
  }, []);

  return { updates: isMac ? updates : null, error, load, change };
}
