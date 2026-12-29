import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const modules = ['@tauri-apps/api/core', '../../src/components/ui/dropdown-menu', '../../src/components/Dictation/ProgramIcon'];
const originals = await Promise.all(modules.map(async (name) => ({ ...await import(name) })));
afterAll(() => { modules.forEach((name, index) => mock.module(name, () => originals[index])); });

let programs: Array<{ id: string; name: string }> | null;
const invoke = mock(async (_command: string, _args?: unknown) => {
  if (!programs) throw 'no answer';
  return programs;
});
mock.module(modules[0], () => ({ ...originals[0], invoke }));
// The real menu needs a browser to open
const Pass = ({ children }: { children?: React.ReactNode }) => <>{children}</>;
const Sub = ({ children }: { onOpenChange: (open: boolean) => void; children: React.ReactNode }) => <>{children}</>;
const Item = ({ children }: { onSelect?: () => void; disabled?: boolean; children: React.ReactNode }) => <li>{children}</li>;
mock.module(modules[1], () => ({
  ...originals[1], DropdownMenuSub: Sub, DropdownMenuSubTrigger: Pass, DropdownMenuPortal: Pass, DropdownMenuSubContent: Pass, DropdownMenuItem: Item,
}));
mock.module(modules[2], () => ({ ProgramIcon: () => null }));
const { OpenIn } = await import('../../src/components/MeetingDetails/OpenIn');

let view: ReactTestRenderer;
const onOpen = mock((_program: string) => {});
const items = () => view.root.findAllByType(Item).map(({ props }) => props);
const unfold = () => act(async () => { view.root.findByType(Sub).props.onOpenChange(true); });
beforeEach(async () => {
  invoke.mockClear();
  onOpen.mockClear();
  await act(async () => { view = create(<OpenIn disabled={false} onOpen={onOpen} />); });
});
afterEach(async () => { await act(async () => { view.unmount(); }); });

test('the programs are read when the menu is opened, and one click opens the meeting', async () => {
  programs = [{ id: 'com.example.editor', name: 'Editor' }, { id: 'com.apple.TextEdit', name: 'TextEdit' }];
  expect(invoke).not.toHaveBeenCalled();
  expect(items()[0].disabled).toBe(true);
  await unfold();
  expect(invoke.mock.calls).toEqual([['list_programs', { markdown: true }]]);
  expect(items()).toHaveLength(2);
  await act(async () => { items()[1].onSelect!(); });
  expect(onOpen.mock.calls).toEqual([['com.apple.TextEdit']]);
});

test.each([[[]], [null]])('without a program it says so: %p', async (known) => {
  programs = known;
  await unfold();
  expect(items()).toHaveLength(1);
  expect(JSON.stringify(view.toJSON())).toContain('No program opens Markdown files');
});
