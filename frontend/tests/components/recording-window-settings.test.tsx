import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const modules = ['@tauri-apps/api/core', '@tauri-apps/api/event', 'sonner'];
const originals = await Promise.all(modules.map(async (name) => ({ ...await import(name) })));
const originalWindow = Object.getOwnPropertyDescriptor(globalThis, 'window');
afterAll(() => { modules.forEach((name, index) => mock.module(name, () => originals[index])); });

const DEFAULTS = {
  supported: true, style: 'classic', keep_on_screen: false, live_text: false, shortcut: 'alt+shift+KeyR' as string | null, template: 'retrospective',
};
let stored: typeof DEFAULTS;
let failure: string | null;
/** Saving waits for this */
let disk: Promise<void>;
const saved = mock((_settings: unknown) => {});
const paused = mock((_paused: boolean) => {});
const showError = mock((_title: string, _options?: unknown) => {});
const events = new Map<string, () => void>();
mock.module('@tauri-apps/api/core', () => ({
  ...originals[0],
  invoke: async (command: string, args?: { settings: Partial<typeof DEFAULTS>; paused?: boolean }) => {
    if (command === 'pause_recording_shortcut') {
      paused(args!.paused!);
      return;
    }
    if (command === 'get_recording_window_settings') return structuredClone(stored);
    if (command !== 'set_recording_window_settings') throw new Error(`Unexpected command: ${command}`);
    await disk;
    if (failure) throw failure;
    saved(args!.settings);
    stored = { ...stored, ...args!.settings };
  },
}));
mock.module('@tauri-apps/api/event', () => ({
  ...originals[1],
  listen: async (name: string, handler: () => void) => {
    events.set(name, handler);
    return () => { events.delete(name); };
  },
}));
mock.module('sonner', () => ({ ...originals[2], toast: { error: showError } }));
const { DictationContext } = await import('../../src/contexts/DictationContext');
const { RecordingWindowProvider } = await import('../../src/contexts/RecordingWindowContext');
const { RecordingWindowSettings } = await import('../../src/components/RecordingWindowSettings');
const { RecordingShortcut } = await import('../../src/components/Settings/RecordingShortcut');

let view: ReactTestRenderer;
const text = () => JSON.stringify(view.toJSON());
const radio = (value: string) => view.root.findByProps({ type: 'radio', value }).props;
const choose = (value: string) => act(async () => { radio(value).onChange(); });
const control = (id: string) => view.root.findByProps({ id, role: 'switch' }).props;
const field = () => view.root.findByProps({ id: 'recording-shortcut', type: 'button' });
const keycaps = () => field().findAllByType('kbd').map(({ props }) => props.children);
const press = (title: string) => act(async () => { view.root.findAllByProps({ title })[0].props.onClick(); });
const listen = () => act(async () => { field().props.onClick(); });
/** Returns whether the key was kept from the rest of the page */
const key = async (code: string, name: string, modifiers = {}, type = 'keydown') => {
  const event = Object.assign(new Event(type, { cancelable: true }), {
    code, key: name, metaKey: false, ctrlKey: false, altKey: false, shiftKey: false, repeat: false, ...modifiers,
  });
  await act(async () => { window.dispatchEvent(event); });
  return event.defaultPrevented;
};

beforeEach(async () => {
  stored = { ...DEFAULTS };
  failure = null;
  disk = Promise.resolve();
  saved.mockClear();
  paused.mockClear();
  showError.mockClear();
  Object.defineProperty(globalThis, 'window', { configurable: true, value: new EventTarget() });
  await act(async () => { view = create(<RecordingWindowProvider><RecordingWindowSettings /><RecordingShortcut /></RecordingWindowProvider>); });
});
afterEach(async () => {
  await act(async () => view.unmount());
  if (originalWindow) Object.defineProperty(globalThis, 'window', originalWindow);
  else Reflect.deleteProperty(globalThis, 'window');
});

test('a choice is saved at once, with the other settings as they are', async () => {
  await choose('mini');
  expect(radio('mini').checked).toBe(true);
  expect(saved.mock.calls).toEqual([[{
    style: 'mini', keep_on_screen: false, live_text: false, shortcut: 'alt+shift+KeyR', template: 'retrospective',
  }]]);
});

test('without a window it cannot be kept on the screen', async () => {
  stored.keep_on_screen = true;
  await choose('none');
  expect(control('keep-on-screen')).toMatchObject({ disabled: true, 'aria-checked': false });
  expect(stored.keep_on_screen).toBe(true);
  expect(text()).toContain('comes as a notification of macOS');
  await choose('classic');
  expect(control('keep-on-screen')).toMatchObject({ disabled: false, 'aria-checked': true });
});

test('a choice that cannot be saved goes back, with the reason', async () => {
  failure = 'The keys are taken';
  await choose('mini');
  expect(radio('classic').checked).toBe(true);
  expect(showError).toHaveBeenCalledWith(expect.any(String), { description: 'The keys are taken' });
});

test('choices made while another one is being saved are all kept', async () => {
  let finish = () => {};
  disk = new Promise((resolve) => { finish = resolve; });
  await choose('mini');
  await act(async () => { view.root.findByProps({ id: 'live-text' }).props.onCheckedChange(true); });
  expect(saved).not.toHaveBeenCalled();
  expect(control('live-text')['aria-checked']).toBe(true);
  await act(async () => { finish(); });
  expect(stored).toMatchObject({ style: 'mini', live_text: true });
  expect(radio('mini').checked).toBe(true);
  expect(control('live-text')['aria-checked']).toBe(true);
});

test('a change in the window itself is shown, and the next choice keeps it', async () => {
  stored.style = 'mini';
  await act(async () => { events.get('recording-window-settings-changed')!(); });
  expect(radio('mini').checked).toBe(true);
  // The event for this one is still on its way
  stored.template = 'daily_standup';
  await act(async () => { view.root.findByProps({ id: 'live-text' }).props.onCheckedChange(true); });
  expect(stored).toMatchObject({ style: 'mini', live_text: true, template: 'daily_standup' });
});

test('only macOS has the window', async () => {
  stored.supported = false;
  await act(async () => { events.get('recording-window-settings-changed')!(); });
  expect(view.toJSON()).toBeNull();
});

test('the field takes the pressed keys', async () => {
  expect(keycaps()).toEqual(['⌥', '⇧', 'R']);
  expect(await key('KeyK', 'k', { metaKey: true })).toBe(false);
  await listen();
  await key('MetaLeft', 'Meta', { metaKey: true });
  expect(keycaps()).toEqual(['⌘']);
  expect(await key('KeyK', 'л', { metaKey: true })).toBe(true);
  expect(stored.shortcut).toBe('cmd+KeyK');
  expect(keycaps()).toEqual(['⌘', 'K']);
  // It listens no more
  expect(await key('KeyL', 'l', { metaKey: true })).toBe(false);
});

test('keys that cannot be a shortcut are explained, and Esc keeps the old one', async () => {
  await listen();
  await key('KeyK', 'k');
  expect(text()).toContain('Add Command, Option or Control');
  await key('Enter', 'Enter', { repeat: true, altKey: true });
  expect(await key('Escape', 'Escape')).toBe(true);
  expect(text()).not.toContain('Add Command, Option or Control');
  expect(keycaps()).toEqual(['⌥', '⇧', 'R']);
  expect(saved).not.toHaveBeenCalled();
});

test('the current shortcut does nothing while the field listens', async () => {
  await listen();
  expect(paused.mock.calls).toEqual([[true]]);
  await key('KeyM', 'm', { metaKey: true });
  expect(paused.mock.calls).toEqual([[true], [false]]);
  // Another program comes to the front
  await listen();
  await act(async () => { window.dispatchEvent(new Event('blur')); });
  expect(paused.mock.calls).toEqual([[true], [false], [true], [false]]);
  await listen();
  await act(async () => view.unmount());
  expect(paused).toHaveBeenLastCalledWith(false);
});

test('the field stops listening when it loses the focus', async () => {
  await listen();
  await act(async () => { field().props.onBlur(); });
  expect(await key('KeyK', 'k', { metaKey: true })).toBe(false);
  expect(stored.shortcut).toBe('alt+shift+KeyR');
});

test('a shortcut can be removed, and the default comes back', async () => {
  expect(view.root.findAllByProps({ title: 'Use Option+Shift+R again' })).toHaveLength(0);
  await press('Remove the shortcut');
  expect(stored.shortcut).toBeNull();
  expect(text()).toContain('Record shortcut');
  await press('Use Option+Shift+R again');
  expect(stored.shortcut).toBe('alt+shift+KeyR');
});

test('keys that dictation has are not taken', async () => {
  const overview = { supported: true, modes: { modes: [{ id: 'a', name: 'Mail', shortcut: 'alt+KeyM' }] }, settings: { shortcut: 'alt+Space', change_mode: null } };
  await act(async () => { view.unmount(); });
  await act(async () => {
    view = create(
      <DictationContext.Provider value={{ overview } as any}>
        <RecordingWindowProvider><RecordingWindowSettings /><RecordingShortcut /></RecordingWindowProvider>
      </DictationContext.Provider>,
    );
  });
  await listen();
  await key('Space', ' ', { altKey: true });
  expect(text()).toContain('Already used by dictation');
  await key('KeyM', 'm', { altKey: true });
  expect(text()).toContain('Already used by the mode “Mail”');
  expect(saved).not.toHaveBeenCalled();
  await key('KeyJ', 'j', { altKey: true });
  expect(stored.shortcut).toBe('alt+KeyJ');
});

test('live text tells which companies get the sound meanwhile', async () => {
  const mode = (id: string, voice_model: string | null, more = {}) => ({ id, name: id, shortcut: null, voice_model, live_text: null, speakers: false, system_sound: false, ...more });
  const show = async (modes: object[]) => {
    await act(async () => { view.unmount(); });
    await act(async () => {
      view = create(
        <DictationContext.Provider value={{ overview: { supported: true, modes: { modes }, settings: {} } } as any}>
          <RecordingWindowProvider><RecordingWindowSettings /></RecordingWindowProvider>
        </DictationContext.Provider>,
      );
    });
    return text();
  };
  // The choice of the mode itself goes first, and speakers are told apart in the whole file
  const others = [mode('a', null), mode('b', 'openai/gpt-transcribe'), mode('c', 'deepgram/nova-3', { live_text: false }), mode('d', 'deepgram/nova-3', { speakers: true })];
  expect(await show(others)).not.toContain('send the sound');
  expect(await show([...others, mode('e', 'deepgram/nova-3'), mode('f', 'deepgram/nova-3')])).toContain('voice model of Deepgram then send the sound while you speak');
});
