import { useContext } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { DictationContext } from '@/contexts/DictationContext';
import { RecordingWindowContext } from '@/contexts/RecordingWindowContext';
import { isSameShortcut, type ShortcutUse, shortcutUses } from '@/lib/shortcutUses';

/** Everything in Tandem that has keys */
export function useShortcutUses(): ShortcutUse[] {
  return shortcutUses(useContext(RecordingWindowContext)?.settings, useContext(DictationContext)?.overview);
}

/** Tells what already uses a shortcut. macOS gives the same keys to a program only once. `own` is the asking field. */
export function useShortcutOwner(own: string): (shortcut: string) => string | null {
  const uses = useShortcutUses();
  return (shortcut) => uses.find(({ id, keys }) => id !== own && isSameShortcut(keys, shortcut))?.name ?? null;
}

/** While a field waits for new keys, no shortcut of Tandem may take them. */
export function pauseAllShortcuts(paused: boolean) {
  for (const command of ['pause_dictation_shortcuts', 'pause_recording_shortcut']) {
    invoke(command, { paused }).catch((error) => console.error('Failed to pause the shortcuts:', error));
  }
}
