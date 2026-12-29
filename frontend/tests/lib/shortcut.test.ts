import { expect, test } from 'bun:test';
import { DEFAULT_SHORTCUT, heldModifiers, readShortcut, shortcutKeycaps, shortcutName } from '../../src/lib/shortcut';

const press = (code: string, modifiers = '', key = code) => ({
  code, key,
  metaKey: modifiers.includes('cmd'), ctrlKey: modifiers.includes('ctrl'),
  altKey: modifiers.includes('alt'), shiftKey: modifiers.includes('shift'),
});

test('a shortcut is stored by the place of the key, whatever the layout types there', () => {
  for (const typed of ['r', 'к', '‰', 'Dead']) {
    expect(readShortcut(press('KeyR', 'alt shift', typed))).toEqual({ shortcut: DEFAULT_SHORTCUT });
  }
  expect(readShortcut(press('Semicolon', 'cmd', 'ж'))).toEqual({ shortcut: 'cmd+Semicolon' });
});

test('modifiers are always stored in the same order', () => {
  expect(readShortcut(press('Digit1', 'shift alt ctrl cmd'))).toEqual({ shortcut: 'cmd+ctrl+alt+shift+Digit1' });
});

test('modifiers alone are not a shortcut yet', () => {
  expect(readShortcut(press('AltLeft', 'alt', 'Alt'))).toBeNull();
  expect(readShortcut(press('MetaRight', 'cmd shift', 'Meta'))).toBeNull();
  expect(heldModifiers(press('MetaRight', 'cmd shift', 'Meta'))).toEqual(['⇧', '⌘']);
});

test('a normal key needs Command, Option or Control, a function key does not', () => {
  for (const modifiers of ['', 'shift']) {
    expect(readShortcut(press('KeyR', modifiers))).toEqual({ problem: expect.stringContaining('Command, Option or Control') });
  }
  expect(readShortcut(press('F5'))).toEqual({ shortcut: 'F5' });
  expect(readShortcut(press('F20', 'shift'))).toEqual({ shortcut: 'shift+F20' });
});

test('an unknown key is refused', () => {
  for (const code of ['', 'Unidentified', 'AudioVolumeUp', 'F21', 'KeyRR']) {
    expect(readShortcut(press(code, 'cmd'))).toEqual({ problem: 'This key cannot be used.' });
  }
});

test('a stored shortcut is shown as on a Mac keyboard, with Command last', () => {
  expect(shortcutKeycaps(DEFAULT_SHORTCUT)).toEqual(['⌥', '⇧', 'R']);
  expect(shortcutKeycaps('cmd+ctrl+Backspace')).toEqual(['⌃', '⌘', '⌫']);
  expect(shortcutKeycaps('F5')).toEqual(['F5']);
  expect(shortcutName(DEFAULT_SHORTCUT)).toBe('Option+Shift+R');
  expect(shortcutName('alt+Space')).toBe('Option+Space');
});

test('a key that works alone has a name too', () => {
  expect(shortcutName('MetaRight')).toBe('Right Command');
  expect(shortcutName('ShiftRight*2')).toBe('Right Shift twice');
  expect(shortcutKeycaps('AltLeft*2')).toEqual(['left ⌥ ×2']);
  expect(shortcutKeycaps('Mouse4')).toEqual(['button 4']);
});
