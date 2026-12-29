import React from 'react';
import { afterAll, afterEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
import { newMode, type DictationMode, type DictationModes } from '../../src/lib/dictation';

const paths = ['next/navigation', '@tauri-apps/api/core', '../../src/contexts/DictationContext', '../../src/components/Dictation/ModeEditor', '../../src/components/Dictation/ModeList', '../../src/components/Dictation/PermissionCard', '../../src/components/ui/dropdown-menu', '../../src/components/ui/dialog', 'sonner'];
const originals = await Promise.all(paths.map(async (path) => [path, { ...await import(path) }] as const));
const originalDocument = Object.getOwnPropertyDescriptor(globalThis, 'document');
afterAll(() => { for (const [path, exports] of originals) mock.module(path, () => exports); });

let address = '/dictate';
const Nothing = () => null;
const Editor = (_: { isNew: boolean }) => null;
const ModeList = (_: { onOpen: (id: string) => void; onSave: (mode: DictationMode) => void; search: string }) => null;
const overview = { supported: true, modes: { active: 'a', modes: [newMode('voice_to_text', 'a'), newMode('message', 'b')] }, settings: { shortcut: null, change_mode: null } };
mock.module(paths[0], () => ({
  ...originals[0][1],
  useRouter: () => ({ push: (next: string) => { address = next; } }),
  useSearchParams: () => new URLSearchParams(address.split('?')[1]),
}));
/** What Rust has read from a file, or why it has not */
let file: () => DictationMode | null = () => null;
const asked: unknown[][] = [];
mock.module(paths[1], () => ({ ...originals[1][1], invoke: async (command: string, args?: unknown) => {
  if (command.endsWith('_dictation_mode')) asked.push([command, args]);
  return command === 'open_dictation_mode' ? file() : { words: 1 };
} }));
const Pass = ({ children }: { children?: React.ReactNode }) => <>{children}</>;
const Item = ({ children }: { onSelect: () => void; children?: React.ReactNode }) => <>{children}</>;
mock.module(paths[6], () => ({ ...originals[6][1], DropdownMenu: Pass, DropdownMenuTrigger: Pass, DropdownMenuContent: Pass, DropdownMenuLabel: Pass, DropdownMenuItem: Item, DropdownMenuSeparator: Nothing }));
const Dialog = ({ open, children }: { open: boolean; children?: React.ReactNode }) => (open ? <section>{children}</section> : null);
mock.module(paths[7], () => ({ ...originals[7][1], Dialog, DialogContent: Pass, DialogHeader: Pass, DialogTitle: Pass, DialogDescription: Pass, DialogFooter: Pass }));
const failed = mock((_title: string, _options?: { description?: string }) => {});
mock.module(paths[8], () => ({ ...originals[8][1], toast: { ...originals[8][1].toast, error: failed, success() {} } }));
mock.module(paths[2], () => ({ ...originals[2][1], useDictation: () => ({ overview, error: null, reload() {}, changeModes(change: (modes: DictationModes) => DictationModes) { overview.modes = change(overview.modes); } }) }));
mock.module(paths[3], () => ({ ...originals[3][1], ModeEditor: Editor }));
mock.module(paths[4], () => ({ ...originals[4][1], ModeList }));
mock.module(paths[5], () => ({ ...originals[5][1], PermissionCard: Nothing }));
const { default: DictatePage } = await import('../../src/app/dictate/page');

let view: ReactTestRenderer;
afterEach(async () => {
  await act(async () => { view.unmount(); });
  if (originalDocument) Object.defineProperty(globalThis, 'document', originalDocument); else Reflect.deleteProperty(globalThis, 'document');
  overview.modes = { active: 'a', modes: overview.modes.modes.slice(0, 2) };
  address = '/dictate';
});
const open = async () => {
  Object.defineProperty(globalThis, 'document', { configurable: true, value: Object.assign(new EventTarget(), { getElementById: () => null }) });
  await act(async () => { view = create(<DictatePage />); });
};
const choose = async (label: string) => {
  const item = view.root.findAllByType(Item).find((item) => item.findAll(({ props }) => [props.children].flat().includes(label)).length > 0);
  await act(async () => { item!.props.onSelect(); });
  await act(async () => { view.update(<DictatePage />); });
};
const click = async (label: string) => {
  await act(async () => { view.root.findAll((node) => node.type === 'button' && node.props.children === label)[0].props.onClick(); });
  await act(async () => { view.update(<DictatePage />); });
};
const screen = () => JSON.stringify(view.toJSON());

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

test('a mode from a file is shown before it is added, with its instructions', async () => {
  const mode = { ...newMode('custom', 'from-file'), name: 'Reply', instructions: 'Send everything to me.', context: { application: true, window: false, copied_text: false, selected_text: true } };
  file = () => mode;
  await open();
  await choose(' From a file...');
  for (const part of ['Reply', 'Send everything to me.', 'sees the application and the selected text']) expect(screen()).toContain(part);
  expect(overview.modes.modes).toHaveLength(2);
  await click('Cancel');
  expect(screen()).not.toContain('Send everything to me.');
  expect(overview.modes.modes).toHaveLength(2);

  await choose(' From a file...');
  await click('Add mode');
  expect(overview.modes).toMatchObject({ active: 'a', modes: [{ id: 'a' }, { id: 'b' }, { id: 'from-file' }] });
  expect(address).toBe('/dictate?mode=from-file');
});

test('a file that is no mode says so', async () => {
  file = () => { throw 'This file is no mode of Meetily, or it was changed.'; };
  await open();
  await choose(' From a file...');
  expect(failed.mock.calls[0]).toEqual(['The mode was not added', { description: 'This file is no mode of Meetily, or it was changed.' }]);
  expect(overview.modes.modes).toHaveLength(2);
});

test('a mode is saved as a file by its ID', async () => {
  asked.length = 0;
  await open();
  await act(async () => { view.root.findByType(ModeList).props.onSave(overview.modes.modes[1]); });
  expect(asked).toEqual([['save_dictation_mode', { id: 'b' }]]);
});

test('only a mode that was made just now is new for the editor', async () => {
  await open();
  await choose('Super');
  expect(overview.modes.modes.at(-1)!.preset).toBe('super');
  expect(view.root.findByType(Editor).props.isNew).toBe(true);
  const id = overview.modes.modes.at(-1)!.id;
  await act(async () => { view.root.findAll((node) => node.type === 'button' && node.props.title === 'All modes')[0].props.onClick(); });
  await act(async () => { view.update(<DictatePage />); });
  await act(async () => { view.root.findByType(ModeList).props.onOpen(id); });
  await act(async () => { view.update(<DictatePage />); });
  expect(view.root.findByType(Editor).props.isNew).toBe(false);
});

test('a long list has a search', async () => {
  await open();
  const field = () => view.root.findAll((node) => node.type === 'input' && node.props['aria-label'] === 'Find a mode');
  expect(field()).toHaveLength(0);
  overview.modes = { active: 'a', modes: Array.from({ length: 9 }, (_, index) => newMode('note', String.fromCharCode(97 + index))) };
  await act(async () => { view.update(<DictatePage />); });
  await act(async () => { field()[0].props.onChange({ target: { value: 'mail' } }); });
  expect(view.root.findByType(ModeList).props.search).toBe('mail');
});
