import { useEffect } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { usePlatform } from '@/hooks/usePlatform';

/** `meeting`: what comes after a recording has not begun yet. `summary`: the user has changed one and not saved it */
type Unfinished = 'meeting' | 'summary';

const unfinished: Unfinished[] = [];
/** Each call waits for the one before, so that the last one counts */
let lastCall: Promise<void> = Promise.resolve();

function tell() {
  const work = [...new Set(unfinished)];
  lastCall = lastCall
    .then(() => invoke<void>('set_unfinished', { work }))
    .catch((error) => console.error('Failed to tell what is not finished:', error));
}

/** Tells Tandem what only the page knows and would lose at a restart: an update waits for it, see src-tauri/src/updates. */
export function useUnfinished(what: Unfinished, isGoingOn: boolean) {
  const isMac = usePlatform() === 'macos';
  useEffect(() => {
    if (!isMac || !isGoingOn) return;
    unfinished.push(what);
    tell();
    return () => {
      unfinished.splice(unfinished.indexOf(what), 1);
      tell();
    };
  }, [isMac, what, isGoingOn]);
}
