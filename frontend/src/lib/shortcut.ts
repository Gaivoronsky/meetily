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

/** Keys and buttons that work alone, for dictation: the name, and what is printed on the key. HotKey.swift has them too */
const LONE_KEYS: Record<string, readonly [name: string, cap: string]> = {
  MetaRight: ['Right Command', 'right ⌘'], AltRight: ['Right Option', 'right ⌥'], ControlRight: ['Right Control', 'right ⌃'],
  ShiftRight: ['Right Shift', 'right ⇧'], Fn: ['Fn', 'fn'],
  MetaLeft: ['Left Command', 'left ⌘'], AltLeft: ['Left Option', 'left ⌥'], ControlLeft: ['Left Control', 'left ⌃'],
  Mouse3: ['Middle mouse button', 'middle button'], Mouse4: ['Mouse button 4', 'button 4'], Mouse5: ['Mouse button 5', 'button 5'],
};
/** "MetaRight*2" is pressed twice */
const TWICE = '*2';
export const isTwice = (shortcut: string) => shortcut.endsWith(TWICE);
const loneKey = (shortcut: string) => LONE_KEYS[shortcut.replace(TWICE, '')];
/** For the choice of a key. A left one alone would start with every shortcut of the other programs, so only twice. */
export const DOUBLE_KEYS = ['MetaRight', 'AltRight', 'ControlRight', 'ShiftRight', 'Fn', 'MetaLeft', 'AltLeft', 'ControlLeft'].map((key) => `${key}${TWICE}`);
export const SINGLE_KEYS = ['MetaRight', 'AltRight', 'ControlRight', 'Fn'];
export const MOUSE_BUTTONS = ['Mouse3', 'Mouse4', 'Mouse5'];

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
  const lone = loneKey(shortcut);
  if (lone) return [isTwice(shortcut) ? `${lone[1]} ×2` : lone[1]];
  const { modifiers, key } = parse(shortcut);
  return [...modifiers.map(({ symbol }) => symbol), key];
}

/** For sentences and screen readers: "Option+Shift+R", "Right Command twice" */
export function shortcutName(shortcut: string): string {
  const lone = loneKey(shortcut);
  if (lone) return isTwice(shortcut) ? `${lone[0]} twice` : lone[0];
  const { modifiers, key } = parse(shortcut);
  return [...modifiers.map(({ name }) => name), key].join('+');
}
