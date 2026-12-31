import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type { Levels } from '@/lib/meetingLight';

// How loud both sides of a running recording are, see src-tauri/src/recording_window/levels.rs. They come ten times a
// second, but not in a pause and not after the recording: what was heard last says nothing then.

const listeners = new Set<(levels: Levels) => void>();
let unlisten: UnlistenFn | null = null;
/** Each call waits for the one before. If one page goes and the next one comes at once, on must not overtake off. */
let lastCall: Promise<void> = Promise.resolve();

function watch(on: boolean) {
  lastCall = lastCall.then(async () => {
    try {
      unlisten?.();
      unlisten = on
        ? await listen<Levels>('recording-levels', ({ payload }) => listeners.forEach((listener) => listener(payload)))
        : null;
      await invoke('watch_recording_levels', { on });
    } catch (error) {
      console.error('Failed to watch the levels of the recording:', error);
    }
  });
}

/** Calls the listener while something is recorded, whenever that begins. Returns what ends it. */
export function watchLevels(listener: (levels: Levels) => void): () => void {
  // The same function can listen twice
  const own = (levels: Levels) => listener(levels);
  listeners.add(own);
  if (listeners.size === 1) watch(true);
  return () => {
    if (listeners.delete(own) && listeners.size === 0) watch(false);
  };
}
