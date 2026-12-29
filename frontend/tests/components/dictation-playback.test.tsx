import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
import { newMode, PENDING, type Dictation } from '../../src/lib/dictation';

const modules = ['@tauri-apps/api/core', '@tauri-apps/api/event', '../../src/contexts/DictationContext'];
const originals = await Promise.all(modules.map(async (name) => ({ ...await import(name) })));
const globals = ['window', 'document', 'requestAnimationFrame', 'cancelAnimationFrame'] as const;
const originalGlobals = globals.map((name) => Object.getOwnPropertyDescriptor(globalThis, name));
const { createObjectURL, revokeObjectURL } = URL;
afterAll(() => {
  modules.forEach((name, index) => mock.module(name, () => originals[index]));
  Object.assign(URL, { createObjectURL, revokeObjectURL });
});

const handlers = new Map<string, (event: { payload: unknown }) => void>();
let stored: Dictation[];
mock.module('@tauri-apps/api/core', () => ({
  ...originals[0],
  invoke: async (command: string) => {
    if (command === 'get_dictation_peaks') return [0.5, 1];
    if (command === 'get_dictation_audio') return new ArrayBuffer(44);
    if (command === 'list_dictations') return stored;
    throw new Error(command);
  },
}));
mock.module('@tauri-apps/api/event', () => ({
  ...originals[1],
  listen: async (name: string, handler: (event: { payload: unknown }) => void) => {
    handlers.set(name, handler);
    return () => { handlers.delete(name); };
  },
}));
mock.module('../../src/contexts/DictationContext', () => ({
  ...originals[2], useDictation: () => ({ overview: { modes: { active: 'a', modes: [newMode('voice_to_text', 'a')] } } }),
}));
const { DictationCard } = await import('../../src/components/Dictation/DictationCard');
const { useDictations } = await import('../../src/components/Dictation/useDictations');

const dictation: Dictation = {
  id: 'one', created_at: '2026-12-29T10:00:00Z', raw_text: 'First. Second. Third.', result: null, error: null, mode_name: 'Voice to text',
  app_id: null, app_name: null, duration_ms: 9000, voice_ms: 100, language_ms: null, words: 3, voice_model: null, language_model: null, prompt: null,
  segments: JSON.stringify([
    { start: 0, end: 2, text: 'First.', speaker: null }, { start: 3, end: 5, text: 'Second.', speaker: null }, { start: 6, end: 9, text: 'Third.', speaker: null },
  ]),
};

/** What the browser would do */
const audio = { currentTime: 0, src: '', onloadedmetadata: () => {}, onerror: () => {}, play: async () => { sound().props.onPlay(); }, pause: () => { sound().props.onPause(); } };
/** The metadata of a sound come right after its address and the listeners */
const element = new Proxy(audio, {
  set(target, name, value) {
    if (name === 'onerror') queueMicrotask(() => target.onloadedmetadata());
    return Reflect.set(target, name, value);
  },
});
const rows = [0, 1, 2].map((index) => ({ offsetTop: index * 100, offsetHeight: 100 }));
const list = { scrollTop: 0, clientHeight: 150, children: rows };
let frame: (() => void) | null;
let view: ReactTestRenderer;
const sound = () => view.root.findByType('audio');
const current = () => view.root.findAll((node) => node.type === 'button' && node.props['aria-current'] === true).map((node) => node.findAllByType('span').at(-1)!.props.children);

beforeEach(() => {
  frame = null;
  handlers.clear();
  Object.assign(list, { scrollTop: 0 });
  const values = { window: globalThis, document: Object.assign(new EventTarget(), { activeElement: {}, body: {} }), requestAnimationFrame: (next: () => void) => { frame = next; return 1; }, cancelAnimationFrame: () => { frame = null; } };
  globals.forEach((name) => Object.defineProperty(globalThis, name, { configurable: true, writable: true, value: values[name] }));
  URL.createObjectURL = () => 'blob:sound';
  URL.revokeObjectURL = () => {};
});
afterEach(async () => {
  await act(async () => { view.unmount(); });
  globals.forEach((name, index) => {
    const original = originalGlobals[index];
    if (original) Object.defineProperty(globalThis, name, original); else delete (globalThis as any)[name];
  });
});

test('the sentence that is playing is marked, and the list follows it', async () => {
  // The same ones at every call, or the menu would look for its place for ever
  const other = Object.assign(new EventTarget(), { focus() {} });
  const createNodeMock = ({ type }: React.ReactElement) => (type === 'ol' ? list : type === 'audio' ? element : other);
  await act(async () => {
    view = create(<DictationCard dictation={dictation} isOpen onToggle={() => {}} onDelete={() => {}} onChanged={() => {}} isSelected={null} onSelect={() => {}} />, { createNodeMock });
  });
  await act(async () => { view.root.findAll((node) => typeof node.props.onValueChange === 'function')[0].props.onValueChange('segments'); });
  expect(current()).toEqual([]);
  await act(async () => { view.root.findAll((node) => node.type === 'button' && node.props.title === 'Play from here')[1].props.onClick(); });
  expect(audio.currentTime).toBe(3);
  await act(async () => { frame!(); });
  expect(current()).toEqual(['Second.']);
  expect(list.scrollTop).toBe(50);
  audio.currentTime = 6.2;
  await act(async () => { frame!(); });
  expect(current()).toEqual(['Third.']);
  expect(list.scrollTop).toBe(150);
  // A click on the wave during a pause goes to another sentence
  await act(async () => { audio.pause(); });
  const wave = view.root.findAll((node) => node.type === 'div' && node.props['aria-hidden'] === 'true' && node.props.onClick)[0];
  await act(async () => { wave.props.onClick({ currentTarget: { getBoundingClientRect: () => ({ left: 0, width: 90 }) }, clientX: 35 }); });
  expect(audio.currentTime).toBe(3.5);
  expect(current()).toEqual(['Second.']);
  await act(async () => { sound().props.onEnded(); });
  expect(current()).toEqual([]);
});

test('a long file tells how far it is', async () => {
  stored = [{ ...dictation, raw_text: '', segments: null, error: PENDING }];
  function History() {
    const { dictations, progress } = useDictations('');
    return dictations?.map((item) => (
      <DictationCard key={item.id} dictation={item} progress={progress[item.id]} isOpen={false} onToggle={() => {}} onDelete={() => {}} onChanged={() => {}} isSelected={null} onSelect={() => {}} />
    ));
  }
  await act(async () => { view = create(<History />); });
  const text = () => view.root.findAllByType('span')[0].props.children;
  expect(text()).toBe('Writing...');
  await act(async () => { handlers.get('dictation-progress')!({ payload: { id: 'one', percent: 45 } }); });
  expect(text()).toBe('Writing... 45%');
  await act(async () => { handlers.get('dictation-progress')!({ payload: { id: 'one', percent: null } }); });
  expect(text()).toBe('Writing...');
});
