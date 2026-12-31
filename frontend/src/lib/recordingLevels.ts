import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type { Levels } from '@/lib/meetingLight';

// How loud both sides of a running recording are, see src-tauri/src/recording_window/levels.rs. They come ten times a
// second, but not in a pause, while a recording is discarded, and after it: what was heard last says nothing then.

interface Listener {
  hear: (levels: Levels) => void;
  fallSilent: () => void;
}
const listeners = new Set<Listener>();
let unlisten: UnlistenFn | null = null;
/** After so long without levels nobody is heard any more. They end without a last zero */
const SILENCE_MS = 500;
let silence: ReturnType<typeof setTimeout> | undefined;

function tell(levels: Levels) {
  clearTimeout(silence);
  silence = setTimeout(() => listeners.forEach(({ fallSilent }) => fallSilent()), SILENCE_MS);
  listeners.forEach(({ hear }) => hear(levels));
}

/** Each call waits for the one before. If one page goes and the next one comes at once, on must not overtake off. */
let lastCall: Promise<void> = Promise.resolve();

function watch(on: boolean) {
  lastCall = lastCall.then(async () => {
    try {
      unlisten?.();
      unlisten = on ? await listen<Levels>('recording-levels', ({ payload }) => tell(payload)) : null;
      await invoke('watch_recording_levels', { on });
    } catch (error) {
      console.error('Failed to watch the levels of the recording:', error);
    }
  });
}

let isWatching = false;

/** Not while the window is hidden, as it mostly is in a call: nobody sees the levels then, and they would come for hours */
function look() {
  const isWanted = listeners.size > 0 && document.visibilityState === 'visible';
  if (isWanted === isWatching) return;
  isWatching = isWanted;
  watch(isWanted);
}

/**
 * Calls `hear` while something is recorded, whenever that begins, and `fallSilent` when no levels come any more, also
 * because the window cannot be seen. Returns what ends it.
 */
export function watchLevels(hear: (levels: Levels) => void, fallSilent: () => void): () => void {
  // The same functions can listen twice
  const own = { hear, fallSilent };
  listeners.add(own);
  if (listeners.size === 1) document.addEventListener('visibilitychange', look);
  look();
  return () => {
    listeners.delete(own);
    if (listeners.size === 0) document.removeEventListener('visibilitychange', look);
    look();
  };
}
