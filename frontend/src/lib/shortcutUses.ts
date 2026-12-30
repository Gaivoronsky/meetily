import type { DictationOverview } from '@/contexts/DictationContext';
import type { RecordingWindowSettings } from '@/contexts/RecordingWindowContext';
import type { DictationModes, DictationSettings } from '@/lib/dictation';
import { DEFAULT_SHORTCUT } from '@/lib/shortcut';

/** Something in Tandem that keys can be chosen for */
export interface ShortcutUse {
  id: string;
  /** For a sentence: "Already used by dictation" */
  name: string;
  /** As it stands alone */
  title: string;
  keys: string | null | undefined;
  /** What it has at first. Null for nothing */
  usual: string | null;
}

/** Where a use of dictation is stored. The others are modes, and `RECORDING`. */
const FIELDS = {
  dictation: 'shortcut', 'push-to-talk': 'push_to_talk', 'toggle-key': 'toggle_key', 'next-mode': 'change_mode',
  answer: 'answer', cancel: 'cancel', send: 'send', 'send-key': 'send_key',
} as const satisfies Record<string, keyof DictationSettings>;
export const RECORDING = 'recording';

type Dictation = Pick<DictationOverview, 'settings' | 'modes'>;

/** Everything that has keys, or can have them. What is not loaded yet is missing. */
export function shortcutUses(recording: Pick<RecordingWindowSettings, 'shortcut'> | null | undefined, dictation: Dictation | null | undefined): ShortcutUse[] {
  const of = (id: keyof typeof FIELDS, name: string, title: string, usual: string | null = null): ShortcutUse => (
    { id, name, title, usual, keys: dictation?.settings[FIELDS[id]] }
  );
  return [
    ...(recording ? [{ id: RECORDING, name: 'the recording of meetings', title: 'Recording of meetings', usual: DEFAULT_SHORTCUT, keys: recording.shortcut }] : []),
    ...(dictation ? [
      of('dictation', 'dictation', 'Dictation', 'alt+Space'),
      of('push-to-talk', 'dictation', 'Extra key of dictation'),
      of('toggle-key', 'dictation', 'Extra key to start and stop a dictation'),
      of('next-mode', 'the next mode of dictation', 'Next mode of dictation', 'alt+shift+KeyK'),
      of('answer', 'answers to coding agents', 'Answers to coding agents', 'alt+shift+Space'),
      of('cancel', 'cancelling a dictation', 'Cancel a dictation', 'Escape'),
      of('send', 'sending a dictation', 'Insert and send a dictation'),
      of('send-key', 'sending a dictation', 'Extra key to insert and send a dictation'),
      ...dictation.modes.modes.map(({ id, name, shortcut }) => ({ id, name: `the mode “${name}”`, title: `Mode “${name}”`, keys: shortcut, usual: null })),
    ] : []),
  ];
}

/** Files that were changed by hand can have the modifiers in another order. */
export function isSameShortcut(one: string | null | undefined, other: string | null | undefined): boolean {
  const parts = (keys: string) => {
    const all = keys.split('+');
    return [...all.slice(0, -1).sort(), all[all.length - 1]].join('+');
  };
  return !!one && !!other && parts(one) === parts(other);
}

/** Uses that have the same keys: macOS gives them to a program only once, so one of these does not work. */
export function sharedShortcuts(uses: ShortcutUse[]): ShortcutUse[][] {
  const isFirst = (use: ShortcutUse, index: number) => uses.findIndex((other) => isSameShortcut(other.keys, use.keys)) === index;
  return uses.filter(isFirst).map((use) => uses.filter((other) => isSameShortcut(other.keys, use.keys))).filter((sharing) => sharing.length > 1);
}

/** What the others get if one of them keeps the keys: their usual ones, if nobody has them, or none. */
export function withoutSharing(uses: ShortcutUse[], sharing: ShortcutUse[], kept: ShortcutUse): Array<{ use: ShortcutUse; keys: string | null }> {
  const taken = uses.map(({ keys }) => keys);
  return sharing.filter((use) => use !== kept).map((use) => {
    const isFree = use.usual !== null && !taken.some((keys) => isSameShortcut(keys, use.usual));
    // Two of them can have the same usual keys only if somebody changes the list above
    if (isFree) taken.push(use.usual);
    return { use, keys: isFree ? use.usual : null };
  });
}

/** The changes by the place where they are stored */
export function storedChanges(changes: Array<{ use: ShortcutUse; keys: string | null }>) {
  const settings: Partial<DictationSettings> = {};
  const ofModes = new Map<string, string | null>();
  let recording: { shortcut: string | null } | null = null;
  for (const { use: { id }, keys } of changes) {
    if (id === RECORDING) recording = { shortcut: keys };
    else if (id in FIELDS) Object.assign(settings, { [FIELDS[id as keyof typeof FIELDS]]: keys });
    else ofModes.set(id, keys);
  }
  const inModes = (modes: DictationModes): DictationModes => (
    { ...modes, modes: modes.modes.map((mode) => (ofModes.has(mode.id) ? { ...mode, shortcut: ofModes.get(mode.id) ?? null } : mode)) }
  );
  return { recording, settings: Object.keys(settings).length > 0 ? settings : null, modes: ofModes.size > 0 ? inModes : null };
}
