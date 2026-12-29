import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
import { newMode, withTuning } from '../../src/lib/dictation';

const paths = [
  '@tauri-apps/api/core', '@tauri-apps/api/event', '../../src/contexts/ConfigContext', '../../src/contexts/SettingsContext',
  '../../src/hooks/usePreferredMicrophone', '../../src/components/Dictation/Statistics', '../../src/components/Settings/CommandLineTool',
  '../../src/components/Dictation/OtherPrograms', '../../src/components/ui/select',
];
const originals = await Promise.all(paths.map(async (path) => ({ ...await import(path) })));
const originalWindow = Object.getOwnPropertyDescriptor(globalThis, 'window');
afterAll(() => { paths.forEach((path, index) => mock.module(path, () => originals[index])); });

let stored: any;
const Nothing = () => null;
const Pass = ({ children }: { children?: React.ReactNode }) => <>{children}</>;
const replace = (index: number, parts: object) => mock.module(paths[index], () => ({ ...originals[index], ...parts }));
replace(0, {
  invoke: async (command: string, args?: any) => {
    if (command === 'get_dictation_overview') return structuredClone(stored);
    if (command === 'get_dictation_stats') return { words: 0, duration_ms: 0 };
    if (command === 'set_dictation_settings') Object.assign(stored, structuredClone(args));
  },
});
replace(1, { listen: async () => () => {} });
let config: object;
replace(2, { useConfig: () => ({ betaFeatures: {}, ...config }) });
replace(3, { useSettings: () => ({ openSettings: () => {} }) });
replace(4, { usePreferredMicrophone: () => null });
replace(5, { Statistics: Nothing });
replace(6, { CommandLineTool: Nothing });
replace(7, { OtherPrograms: Nothing });
// The lists are open, so that their lines can be seen
function Select({ children }: { value: string; onValueChange: (value: string) => void; children?: React.ReactNode }) { return <>{children}</>; }
replace(8, {
  Select, SelectContent: Pass, SelectValue: Nothing, SelectTrigger: ({ id }: { id: string }) => <i id={id} />,
  SelectItem: ({ value, disabled, children }: { value: string; disabled?: boolean; children: React.ReactNode }) => <option value={value} disabled={disabled}>{children}</option>,
});
const { DictationProvider } = await import('../../src/contexts/DictationContext');
const { RecordingWindowContext } = await import('../../src/contexts/RecordingWindowContext');
const { DictationShortcuts } = await import('../../src/components/Settings/DictationShortcuts');
const { OtherSettings } = await import('../../src/components/Settings/OtherSettings');
const { TextInputSettings } = await import('../../src/components/Settings/TextInputSettings');
const { HomeSummary } = await import('../../src/app/_components/HomeSummary');

let view: ReactTestRenderer;
const show = (page: React.ReactElement) => act(async () => { view = create(<DictationProvider>{page}</DictationProvider>); });
const list = (id: string) => view.root.findAllByType(Select).find((select) => select.findAllByProps({ id }).length > 0)!;
const choose = (id: string, key: string) => act(async () => { list(id).props.onValueChange(key); });
const line = (id: string, key: string) => list(id).findAllByType('option').find(({ props }) => props.value === key)?.props;
const text = (children: React.ReactNode) => [children].flat().filter(Boolean).join('');
const home = async (settings: object, trusted = true) => {
  Object.assign(stored.settings, { push_to_talk: null, mouse_button: null, shortcut: null }, settings);
  stored.trusted = trusted;
  await show(<HomeSummary cards={[]} hasMicrophone onLanguage={() => {}} />);
  const column = view.root.findByProps({ title: 'Shortcuts of dictation', type: 'button' });
  const words = (node: any): string => (typeof node === 'string' ? node : node.children.map(words).join(' '));
  return words(column).replace(/\s+/g, ' ');
};

beforeEach(() => {
  config = { selectedDevices: {}, selectedLanguage: 'auto', transcriptModelConfig: { provider: 'parakeet', model: 'small' } };
  Object.defineProperty(globalThis, 'window', { configurable: true, value: new EventTarget() });
  stored = {
    supported: true, trusted: true, sees_screen: false, vocabulary: [], modes: { active: 'a', modes: [newMode('voice_to_text', 'a')] },
    settings: { shortcut: 'alt+Space', push_to_talk: null, mouse_button: null, change_mode: null, answer: null, cancel: 'Escape', send: null, send_key: null, other_sound: 'pause', keep_model_seconds: 300, volume: 0.7 },
  };
});
afterEach(async () => {
  await act(async () => { view.unmount(); });
  if (originalWindow) Object.defineProperty(globalThis, 'window', originalWindow); else delete (globalThis as any).window;
});

test('a single key and a button of the mouse work side by side', async () => {
  await show(<DictationShortcuts />);
  await choose('push-to-talk', 'MetaRight');
  await choose('mouse-button', 'Mouse4');
  expect(stored.settings).toMatchObject({ push_to_talk: 'MetaRight', mouse_button: 'Mouse4' });
  expect(line('push-to-talk', 'Mouse4')).toBeUndefined();
  await choose('mouse-button', 'off');
  expect(stored.settings).toMatchObject({ push_to_talk: 'MetaRight', mouse_button: null });
});

test('the left keys are offered only twice', async () => {
  await show(<DictationShortcuts />);
  expect(text(line('push-to-talk', 'MetaLeft*2')!.children)).toBe('Left Command twice');
  expect(text(line('send-key', 'ControlLeft*2')!.children)).toBe('Left Control twice');
  expect(line('push-to-talk', 'MetaLeft')).toBeUndefined();
});

test('one key can end a dictation and, pressed twice, send it', async () => {
  stored.settings.send_key = 'MetaRight*2';
  await show(<DictationShortcuts />);
  await choose('push-to-talk', 'MetaRight');
  // Nothing was cleared, and the wait is explained
  expect(stored.settings).toMatchObject({ push_to_talk: 'MetaRight', send_key: 'MetaRight*2' });
  expect(JSON.stringify(view.toJSON())).toContain('a second one may follow');
});

test('a key that something else needs is named and cannot be chosen', async () => {
  Object.assign(stored.settings, { push_to_talk: 'Fn*2', send_key: 'MetaRight*2' });
  await show(<DictationShortcuts />);
  expect(line('push-to-talk', 'MetaRight*2')!.disabled).toBe(true);
  expect(text(line('push-to-talk', 'MetaRight*2')!.children)).toBe('Right Command twice (already used by sending a dictation)');
  expect(text(line('send-key', 'Fn*2')!.children)).toBe('Fn twice (already used by dictation)');
  expect(line('send-key', 'MetaRight*2')!.disabled).toBe(false);
});

test('one key can be held to talk and, pressed twice, start a dictation', async () => {
  stored.settings.push_to_talk = 'MetaRight';
  await show(<DictationShortcuts />);
  const page = () => JSON.stringify(view.toJSON());
  expect(page()).toContain('A single key that does the same.');
  await choose('toggle-key', 'MetaRight*2');
  expect(stored.settings).toMatchObject({ push_to_talk: 'MetaRight', toggle_key: 'MetaRight*2' });
  expect(page()).toContain('A short tap does nothing.');
  expect(page()).toContain('Two presses start a dictation without holding a key');
  expect(text(line('send-key', 'MetaRight*2')!.children)).toContain('already used by dictation');
  await choose('toggle-key', 'off');
  expect(stored.settings.toggle_key).toBeNull();
});

test('a tap cannot start a dictation if the same key is held after two presses', async () => {
  Object.assign(stored.settings, { push_to_talk: 'Fn*2', toggle_key: 'AltRight' });
  await show(<DictationShortcuts />);
  expect(line('toggle-key', 'Fn')!.disabled).toBe(true);
  expect(line('toggle-key', 'MetaRight')!.disabled).toBe(false);
  expect(line('push-to-talk', 'AltRight*2')!.disabled).toBe(true);
  expect(line('push-to-talk', 'AltRight')!.disabled).toBe(true);
  expect(line('push-to-talk', 'Fn*2')!.disabled).toBe(false);
});

test('the key that starts with a tap can also send', async () => {
  Object.assign(stored.settings, { push_to_talk: 'MetaRight', toggle_key: 'Fn', send_key: 'MetaRight*2' });
  await show(<DictationShortcuts />);
  expect(JSON.stringify(view.toJSON())).not.toContain('a second one may follow');
  await choose('send-key', 'Fn*2');
  expect(JSON.stringify(view.toJSON())).toContain('a second one may follow');
});

test('arrows and numbers are promised only for keys that can be held', async () => {
  const about = 'arrows and numbers choose too';
  stored.settings.change_mode = 'alt+shift+KeyK';
  await show(<DictationShortcuts />);
  expect(JSON.stringify(view.toJSON())).toContain(about);
  await act(async () => { view.unmount(); });
  stored.settings.change_mode = 'F5';
  await show(<DictationShortcuts />);
  expect(JSON.stringify(view.toJSON())).not.toContain(about);
});

test('Shift can send only where a text is inserted', async () => {
  const shift = () => view.root.findByProps({ id: 'shift-sends', role: 'switch' }).props;
  Object.assign(stored.settings, { auto_paste: true, shift_sends: true });
  await show(<TextInputSettings />);
  expect(shift()).toMatchObject({ disabled: false, 'aria-checked': true });
  await act(async () => { view.unmount(); });
  stored.settings.auto_paste = false;
  await show(<TextInputSettings />);
  // The choice stays for the time when texts are inserted again
  expect(shift()).toMatchObject({ disabled: true, 'aria-checked': true });
  expect(JSON.stringify(view.toJSON())).toContain('Needs “Insert where the cursor is”');
  await act(async () => { view.unmount(); });
  stored.modes.modes.push({ ...newMode('mail', 'b'), auto_paste: true });
  await show(<TextInputSettings />);
  expect(shift().disabled).toBe(false);
  await act(async () => { view.unmount(); });
  // At one place of a mode
  stored.modes.modes[1] = withTuning({ ...newMode('mail', 'b'), sites: ['example.com'] }, 'example.com', { auto_paste: true });
  await show(<TextInputSettings />);
  expect(shift().disabled).toBe(false);
});

test('a choice about links in the settings answers their question too', async () => {
  await show(<OtherSettings />);
  const turn = (isOn: boolean) => act(async () => { view.root.findByProps({ id: 'allow-links', role: undefined }).props.onCheckedChange(isOn); });
  await turn(true);
  expect(stored.settings).toMatchObject({ allow_links: true, links_asked: true });
  await turn(false);
  expect(stored.settings).toMatchObject({ allow_links: false, links_asked: true });
});

test('Home shows the keys that dictate', async () => {
  expect(await home({ shortcut: 'alt+Space' })).toBe('Dictate Press ⌥ Space');
  expect(await home({ shortcut: 'alt+Space', push_to_talk: 'MetaRight' })).toBe('Dictate Hold right ⌘');
  // macOS does not let Meetily hear a single key yet
  expect(await home({ shortcut: 'alt+Space', push_to_talk: 'MetaRight' }, false)).toBe('Dictate Press ⌥ Space');
  expect(await home({ push_to_talk: 'Fn*2' })).toBe('Dictate Press fn ×2');
  expect(await home({ mouse_button: 'Mouse3' })).toBe('Dictate Press middle button');
  expect(await home({})).toBe('Dictate Choose a shortcut');
});

test('no key of a long shortcut is cut off on Home', async () => {
  expect(await home({ shortcut: 'ctrl+alt+shift+F19' })).toBe('Dictate Press ⌃ ⌥ ⇧ F19');
  const keys = view.root.findAllByType('kbd');
  expect(keys).toHaveLength(4);
  for (const { props, parent } of keys) {
    expect(props.className).not.toContain('truncate');
    expect(parent!.props.className).toContain('shrink-0');
  }
  // Their column is as wide as they are, and the others share the rest
  expect(view.root.findAll(({ type, props }) => type === 'div' && String(props.className).includes('grid-cols-[minmax(max-content,1fr)]'))).toHaveLength(1);
});

test('Home names Cohere and its language, and a click offers another one', async () => {
  const onLanguage = mock(() => {});
  config = { selectedDevices: {}, selectedLanguage: 'de', transcriptModelConfig: { provider: 'cohere', model: 'transcribe-2' } };
  await show(<HomeSummary cards={[]} hasMicrophone onLanguage={onLanguage} />);
  view.root.findByProps({ title: 'Cohere (transcribe-2), German', type: 'button' }).props.onClick();
  expect(onLanguage).toHaveBeenCalledTimes(1);
});

test('without a window nothing can stay in it, and the choice is kept for later', async () => {
  const row = async (style: 'none' | 'mini') => {
    stored.settings.window_stays = true;
    await show(<RecordingWindowContext.Provider value={{ settings: { style } } as any}><OtherSettings /></RecordingWindowContext.Provider>);
    return view.root.findByProps({ id: 'window-stays', role: 'switch' }).props;
  };
  expect(await row('mini')).toMatchObject({ disabled: false, 'aria-checked': true });
  await act(async () => { view.unmount(); });
  expect(await row('none')).toMatchObject({ disabled: true, 'aria-checked': false });
  expect(JSON.stringify(view.toJSON())).toContain('Requires the classic or the mini window');
  expect(stored.settings.window_stays).toBe(true);
});
