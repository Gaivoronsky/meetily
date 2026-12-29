import { useContext } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { DictationContext } from '@/contexts/DictationContext';
import { RecordingWindowContext } from '@/contexts/RecordingWindowContext';

/** Tells what already uses a shortcut. macOS gives the same keys to a program only once. `own` is the asking field. */
export function useShortcutOwner(own: string): (shortcut: string) => string | null {
  const dictation = useContext(DictationContext)?.overview;
  const recording = useContext(RecordingWindowContext)?.settings;
  return (shortcut) => {
    const owners: Array<[string, string, string | null | undefined]> = [
      ['recording', 'the recording of meetings', recording?.shortcut],
      ['dictation', 'dictation', dictation?.settings.shortcut],
      ['push-to-talk', 'dictation', dictation?.settings.push_to_talk],
      ['toggle-key', 'dictation', dictation?.settings.toggle_key],
      ['next-mode', 'the next mode of dictation', dictation?.settings.change_mode],
      ['answer', 'answers to coding agents', dictation?.settings.answer],
      ['cancel', 'cancelling a dictation', dictation?.settings.cancel],
      ['send', 'sending a dictation', dictation?.settings.send],
      ['send-key', 'sending a dictation', dictation?.settings.send_key],
      ...(dictation?.modes.modes ?? []).map(({ id, name, shortcut: keys }): [string, string, string | null] => [id, `the mode “${name}”`, keys]),
    ];
    return owners.find(([id, , keys]) => id !== own && keys === shortcut)?.[1] ?? null;
  };
}

/** While a field waits for new keys, no shortcut of Meetily may take them. */
export function pauseAllShortcuts(paused: boolean) {
  for (const command of ['pause_dictation_shortcuts', 'pause_recording_shortcut']) {
    invoke(command, { paused }).catch((error) => console.error('Failed to pause the shortcuts:', error));
  }
}
