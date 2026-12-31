import { useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

/** What is not in the history yet, see src-tauri/src/dictation/live.rs */
export interface LiveDictation {
  /** The dictation that is being spoken */
  listening: { mode_name: string; app_id: string | null; app_name: string | null } | null;
  /** The company that has not answered for a while */
  slow: string | null;
}

const NOTHING: LiveDictation = { listening: null, slow: null };

/** `onEnd` runs before a spoken dictation goes, so that what takes its place can be there already. */
export function useLiveDictation(onEnd?: () => Promise<void>): LiveDictation {
  const [live, setLive] = useState(NOTHING);
  const isListening = useRef(false);
  const end = useRef(onEnd);
  end.current = onEnd;

  useEffect(() => {
    let last = 0;
    const show = async (next: LiveDictation) => {
      const current = ++last;
      if (isListening.current && !next.listening) await end.current?.();
      // The next dictation may have begun meanwhile
      if (current !== last) return;
      isListening.current = next.listening !== null;
      setLive(next);
    };
    const listening = listen<LiveDictation>('live-dictation', ({ payload }) => { void show(payload); });
    // The page may open in the middle of a dictation
    invoke<LiveDictation | null>('get_live_dictation')
      .then((now) => { if (last === 0 && now) void show(now); })
      .catch((error) => console.error('Failed to look for a running dictation:', error));
    return () => {
      last = Infinity;
      void listening.then((stop) => stop());
    };
  }, []);

  return live;
}

/** Whether a dictation listens, also while its microphone is still being opened */
export function useIsDictating(): boolean {
  const { listening } = useLiveDictation();
  const [isStarting, setIsStarting] = useState(false);

  useEffect(() => {
    const events = [
      listen('dictation-starting', () => setIsStarting(true)),
      listen('dictation-cancelled', () => setIsStarting(false)),
      // Without a dictation it is about the one before, whose sound is saved until now
      listen<LiveDictation>('live-dictation', ({ payload }) => { if (payload.listening) setIsStarting(false); }),
    ];
    return () => events.forEach((event) => { void event.then((stop) => stop()); });
  }, []);

  return isStarting || listening !== null;
}
