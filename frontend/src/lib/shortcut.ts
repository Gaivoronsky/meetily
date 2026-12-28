/**
 * A shortcut is stored as "alt+shift+KeyR": the modifiers, then KeyboardEvent.code.
 * The code is the place of the key. The letter is not used, because it depends on the layout: KeyR types "к" in Russian.
 */
export const DEFAULT_SHORTCUT = 'alt+shift+KeyR';

type PressedKeys = Pick<KeyboardEvent, 'code' | 'key' | 'metaKey' | 'ctrlKey' | 'altKey' | 'shiftKey'>;

/** In the stored order */
const MODIFIERS = [
  { id: 'cmd', pressed: 'metaKey', symbol: '⌘', name: 'Command' },
  { id: 'ctrl', pressed: 'ctrlKey', symbol: '⌃', name: 'Control' },
  { id: 'alt', pressed: 'altKey', symbol: '⌥', name: 'Option' },
  { id: 'shift', pressed: 'shiftKey', symbol: '⇧', name: 'Shift' },
] as const;

/** macOS writes Command last */
const SHOWN_MODIFIERS = [...MODIFIERS.slice(1), MODIFIERS[0]];

const MODIFIER_KEYS = ['Meta', 'Control', 'Alt', 'Shift', 'CapsLock', 'Fn'];
const FUNCTION_KEY = /^F([1-9]|1\d|20)$/;

/** The recording window knows the same keys: src-tauri/recording-window/HotKey.swift */
const KEY_NAMES: Record<string, string> = {
  Escape: 'esc', Space: 'Space', Enter: '↩', Tab: '⇥', Backspace: '⌫', Delete: '⌦',
  ArrowUp: '↑', ArrowDown: '↓', ArrowLeft: '←', ArrowRight: '→', Home: '↖', End: '↘', PageUp: '⇞', PageDown: '⇟',
  Minus: '-', Equal: '=', BracketLeft: '[', BracketRight: ']', Backslash: '\\', Semicolon: ';', Quote: "'",
  Backquote: '`', IntlBackslash: '§', Comma: ',', Period: '.', Slash: '/',
};

/** What is printed on the key, or null for a key that cannot be a part of a shortcut */
function keyName(code: string): string | null {
  const letterOrDigit = /^(?:Key([A-Z])|Digit(\d))$/.exec(code);
  if (letterOrDigit) return letterOrDigit[1] ?? letterOrDigit[2];
  return FUNCTION_KEY.test(code) ? code : KEY_NAMES[code] ?? null;
}

/** The stored form of the pressed keys, or what is wrong with them. Null while only modifiers are pressed. */
export function readShortcut(keys: PressedKeys): { shortcut: string } | { problem: string } | null {
  if (MODIFIER_KEYS.includes(keys.key)) return null;
  if (!keyName(keys.code)) return { problem: 'This key cannot be used.' };
  if (!keys.metaKey && !keys.ctrlKey && !keys.altKey && !FUNCTION_KEY.test(keys.code)) {
    return { problem: 'Add Command, Option or Control, or use a function key.' };
  }
  const modifiers = MODIFIERS.filter(({ pressed }) => keys[pressed]).map(({ id }) => id);
  return { shortcut: [...modifiers, keys.code].join('+') };
}

/** Symbols of the modifiers that are held down */
export const heldModifiers = (keys: PressedKeys): string[] =>
  SHOWN_MODIFIERS.filter(({ pressed }) => keys[pressed]).map(({ symbol }) => symbol);

function parse(shortcut: string) {
  const keys = shortcut.split('+');
  const code = keys[keys.length - 1];
  return { modifiers: SHOWN_MODIFIERS.filter(({ id }) => keys.includes(id)), key: keyName(code) ?? code };
}

/** One text for each keycap: ⌥ ⇧ R */
export function shortcutKeycaps(shortcut: string): string[] {
  const { modifiers, key } = parse(shortcut);
  return [...modifiers.map(({ symbol }) => symbol), key];
}

/** For sentences and screen readers: "Option+Shift+R" */
export function shortcutName(shortcut: string): string {
  const { modifiers, key } = parse(shortcut);
  return [...modifiers.map(({ name }) => name), key].join('+');
}
