import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
import { newMode, type DictationMode, type DictationModes } from '../../src/lib/dictation';

const paths = ['../../src/components/ui/dropdown-menu', '../../src/components/Dictation/languageModel', '../../src/components/Dictation/ProgramIcon'];
const originals = await Promise.all(paths.map(async (path) => [path, { ...await import(path) }] as const));
afterAll(() => { for (const [path, exports] of originals) mock.module(path, () => exports); });
const Pass = ({ children }: { children?: React.ReactNode }) => <>{children}</>;
/** Closed, unless it is told to be open */
const Menu = ({ open = false, children }: { open?: boolean; onOpenChange?: (isOpen: boolean) => void; children?: React.ReactNode }) => <menu data-open={open}>{children}</menu>;
const Item = ({ disabled, onSelect, children }: { disabled?: boolean; onSelect: () => void; children?: React.ReactNode }) => <button disabled={disabled} onClick={onSelect}>{children}</button>;
mock.module(paths[0], () => ({ ...originals[0][1], DropdownMenu: Menu, DropdownMenuTrigger: Pass, DropdownMenuContent: Pass, DropdownMenuItem: Item, DropdownMenuSeparator: () => null }));
mock.module(paths[1], () => ({ ...originals[1][1], useLanguageModelName: () => (model: string) => model }));
mock.module(paths[2], () => ({ ...originals[2][1], ProgramIcon: () => null }));
const { ModeList } = await import('../../src/components/Dictation/ModeList');

let modes: DictationModes;
let view: ReactTestRenderer;
const saved: DictationMode[] = [];
const copied: DictationMode[] = [];
const draw = (search?: string) => (
  <ModeList
    modes={modes} search={search} onOpen={() => {}} onDelete={() => {}} onSave={(mode) => saved.push(mode)} onDuplicate={(mode) => copied.push(mode)}
    onChange={(change) => { modes = change(modes); }}
  />
);
const show = (search?: string) => act(async () => { view = create(draw(search)); });
const rows = () => view.root.findAllByType('li');
const names = () => rows().map((row) => row.findAll((node) => node.type === 'button' && node.props.title)[0].props.title);
const openMenus = () => view.root.findAll((node) => node.type === 'menu' && node.props['data-open']);
/** `isInRow`: not in a menu, which is in the row only for React */
const rightClick = async (index: number, isInRow = true) => {
  const preventDefault = mock(() => {});
  const currentTarget = { getBoundingClientRect: () => ({ left: 100, top: 40 }), contains: () => isInRow };
  await act(async () => { rows()[index].props.onContextMenu({ preventDefault, currentTarget, target: {}, clientX: 130, clientY: 55 }); });
  expect(preventDefault).toHaveBeenCalledTimes(1);
};
beforeEach(() => {
  modes = { active: 'a', modes: [newMode('voice_to_text', 'a'), { ...newMode('mail', 'b'), name: 'Work' }, newMode('note', 'c')] };
  saved.length = 0;
  copied.length = 0;
});
afterEach(async () => { await act(async () => { view.unmount(); }); });

test('a right click opens the menu of that mode at the pointer', async () => {
  await show();
  expect(openMenus()).toHaveLength(0);
  await rightClick(1);
  expect(openMenus()).toHaveLength(1);
  const [menu] = openMenus();
  expect(menu.findAll((node) => node.type === 'span')[0].props.style).toEqual({ left: 30, top: 15 });
  const labels = menu.findAllByType(Item).map(({ props }) => [props.children].flat().at(-1).trim());
  expect(labels).toEqual(['Make active', 'Duplicate', 'Save as file...', 'Move up', 'Move down', 'Delete']);
  await act(async () => { menu.findAllByType(Item)[0].props.onSelect(); });
  expect(modes.active).toBe('b');
  await act(async () => { menu.findAllByType(Item)[2].props.onSelect(); });
  await act(async () => { menu.findAllByType(Item)[1].props.onSelect(); });
  expect([saved, copied].map((modes) => modes.map(({ id }) => id))).toEqual([['b'], ['b']]);

  // Another mode has its own, and a click somewhere else closes it
  await rightClick(2);
  expect(openMenus()).toHaveLength(1);
  await act(async () => { view.root.findAllByType(Menu).find(({ props }) => props.open)!.props.onOpenChange(false); });
  expect(openMenus()).toHaveLength(0);
  await rightClick(1, false);
  expect(openMenus()).toHaveLength(0);
});

test('a search shows the modes with this name or preset, and moves the right one', async () => {
  await show(' MAIL ');
  expect(names()).toEqual(['Work']);
  // A row cannot be dragged past those that are not shown
  expect(view.root.findAll((node) => typeof node.props.onPointerDown === 'function')).toHaveLength(0);
  await act(async () => { view.root.findAllByType(Item).find(({ props }) => [props.children].flat().at(-1) === 'Move up')!.props.onSelect(); });
  expect(modes.modes.map(({ id }) => id)).toEqual(['b', 'a', 'c']);
  await act(async () => { view.update(draw('xyz')); });
  expect(JSON.stringify(view.toJSON())).toContain('There is no mode with this name.');
  await act(async () => { view.update(draw('')); });
  expect(rows()).toHaveLength(3);
});
