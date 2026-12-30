import { expect, test } from 'bun:test';
import { newMode } from '../../src/lib/dictation';
import { isSameShortcut, sharedShortcuts, shortcutUses, storedChanges, withoutSharing } from '../../src/lib/shortcutUses';

const NOTHING = { shortcut: null, push_to_talk: null, toggle_key: null, change_mode: null, answer: null, cancel: 'Escape', send: null, send_key: null };
const uses = (recording: string | null, settings: object, ofMode: string | null = null) => shortcutUses(
  { shortcut: recording }, { settings: { ...NOTHING, ...settings } as never, modes: { active: 'mail', modes: [{ ...newMode('voice_to_text', 'mail'), name: 'Mail', shortcut: ofMode }] } },
);
const shared = (all: ReturnType<typeof uses>) => sharedShortcuts(all).map((sharing) => sharing.map(({ id }) => id));
/** What the others have when this one keeps the keys */
const after = (all: ReturnType<typeof uses>, kept: string) => {
  const sharing = sharedShortcuts(all)[0];
  return withoutSharing(all, sharing, sharing.find(({ id }) => id === kept)!).map(({ use, keys }) => [use.id, keys]);
};

test('every pair of uses is found, whatever has brought it', () => {
  expect(shared(uses('alt+shift+KeyR', { shortcut: 'alt+Space', answer: 'alt+shift+Space' }, 'alt+KeyM'))).toEqual([]);
  expect(shared(uses('alt+Space', { shortcut: 'alt+Space' }))).toEqual([['recording', 'dictation']]);
  expect(shared(uses('alt+KeyM', { change_mode: 'cmd+KeyM', send: 'cmd+KeyM' }, 'alt+KeyM'))).toEqual([['recording', 'mail'], ['next-mode', 'send']]);
  expect(shared(uses('alt+Space', { shortcut: 'alt+Space', cancel: 'alt+Space' }))).toEqual([['recording', 'dictation', 'cancel']]);
  // One key that is pressed once or twice can do two things
  expect(shared(uses(null, { push_to_talk: 'MetaRight', toggle_key: 'MetaRight*2' }))).toEqual([]);
  expect(shared(uses(null, { push_to_talk: 'Fn', toggle_key: 'Fn' }))).toEqual([['push-to-talk', 'toggle-key']]);
  expect(shared(shortcutUses(null, null))).toEqual([]);
});

test('the order of the modifiers in a file does not matter', () => {
  expect(isSameShortcut('shift+alt+KeyR', 'alt+shift+KeyR')).toBe(true);
  expect(isSameShortcut('alt+KeyR', 'alt+shift+KeyR')).toBe(false);
  expect(isSameShortcut(null, null)).toBe(false);
});

test('the other one gets its usual keys only if they are free', () => {
  const both = uses('alt+Space', { shortcut: 'alt+Space' });
  expect(after(both, 'dictation')).toEqual([['recording', 'alt+shift+KeyR']]);
  // These are the usual keys of dictation, so it gets none
  expect(after(both, 'recording')).toEqual([['dictation', null]]);
  expect(after(uses('alt+Space', { shortcut: 'alt+Space' }, 'shift+alt+KeyR'), 'dictation')).toEqual([['recording', null]]);
  expect(after(uses('alt+KeyM', {}, 'alt+KeyM'), 'recording')).toEqual([['mail', null]]);
});

test('each change goes to the place where it is stored', () => {
  const all = uses('alt+Space', { shortcut: 'alt+Space', change_mode: 'alt+Space' }, 'alt+Space');
  const sharing = sharedShortcuts(all)[0];
  const kept = (id: string) => storedChanges(withoutSharing(all, sharing, sharing.find((use) => use.id === id)!));
  const changes = kept('recording');
  expect(changes.recording).toBeNull();
  expect(changes.settings).toEqual({ shortcut: null, change_mode: 'alt+shift+KeyK' });
  const mode = { ...newMode('voice_to_text', 'mail'), shortcut: 'alt+Space' };
  const other = { ...newMode('voice_to_text', 'other'), shortcut: 'F5' };
  expect(changes.modes!({ active: 'mail', modes: [mode, other] })).toEqual({ active: 'mail', modes: [{ ...mode, shortcut: null }, other] });
  expect(kept('mail')).toMatchObject({ recording: { shortcut: 'alt+shift+KeyR' }, modes: null });
});
