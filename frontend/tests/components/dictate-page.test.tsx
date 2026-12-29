import React from 'react';
import { afterAll, afterEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
import { newMode } from '../../src/lib/dictation';

const paths = ['next/navigation', '@tauri-apps/api/core', '../../src/contexts/DictationContext', '../../src/components/Dictation/ModeEditor', '../../src/components/Dictation/ModeList', '../../src/components/Dictation/PermissionCard'];
const originals = await Promise.all(paths.map(async (path) => [path, { ...await import(path) }] as const));
const originalDocument = Object.getOwnPropertyDescriptor(globalThis, 'document');
afterAll(() => { for (const [path, exports] of originals) mock.module(path, () => exports); });

let address = '/dictate';
const Nothing = () => null;
const ModeList = (_: { onOpen: (id: string) => void }) => null;
const modes = { active: 'a', modes: [newMode('voice_to_text', 'a'), newMode('message', 'b')] };
const overview = { supported: true, modes, settings: { shortcut: null, change_mode: null } };
mock.module(paths[0], () => ({
  ...originals[0][1],
  useRouter: () => ({ push: (next: string) => { address = next; } }),
  useSearchParams: () => new URLSearchParams(address.split('?')[1]),
}));
mock.module(paths[1], () => ({ ...originals[1][1], invoke: async () => ({ words: 1 }) }));
mock.module(paths[2], () => ({ ...originals[2][1], useDictation: () => ({ overview, error: null, reload() {}, changeModes() {} }) }));
mock.module(paths[3], () => ({ ...originals[3][1], ModeEditor: Nothing }));
mock.module(paths[4], () => ({ ...originals[4][1], ModeList }));
mock.module(paths[5], () => ({ ...originals[5][1], PermissionCard: Nothing }));
const { default: DictatePage } = await import('../../src/app/dictate/page');

let view: ReactTestRenderer;
afterEach(async () => {
  await act(async () => { view.unmount(); });
  if (originalDocument) Object.defineProperty(globalThis, 'document', originalDocument); else Reflect.deleteProperty(globalThis, 'document');
});

test('a mode comes from the right and the list from the left, but only after a click there', async () => {
  Object.defineProperty(globalThis, 'document', { configurable: true, value: Object.assign(new EventTarget(), { getElementById: () => null }) });
  const show = () => act(async () => { view.update(<DictatePage />); });
  const from = () => {
    const { className } = view.root.findAll((node) => node.type === 'div' && String(node.props.className).includes('max-w-[720px]'))[0].props;
    return /slide-in-from-(\w+)/.exec(className)?.[1];
  };
  await act(async () => { view = create(<DictatePage />); });
  expect(from()).toBeUndefined();
  await act(async () => { view.root.findByType(ModeList).props.onOpen('b'); });
  // The list, if the other page takes a moment
  address = '/dictate';
  await show();
  expect(from()).toBeUndefined();
  address = '/dictate?mode=b';
  await show();
  expect(from()).toBe('right');
  await act(async () => { view.root.findAll((node) => node.type === 'button' && node.props.title === 'All modes')[0].props.onClick(); });
  await show();
  expect(from()).toBe('left');
});
