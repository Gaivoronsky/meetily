import React from 'react';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestInstance, type ReactTestRenderer } from 'react-test-renderer';
import type { DataPlace, DataPlaceNews, DataProposal } from '../../src/lib/dataPlace';

const modules = ['@tauri-apps/api/core', 'sonner', '../../src/components/ui/dialog', '../../src/hooks/usePlatform'];
const originals = await Promise.all(modules.map(async (name) => ({ ...await import(name) })));
afterAll(() => { modules.forEach((name, index) => mock.module(name, () => originals[index])); });

const answers: Record<string, () => unknown> = {};
const calls = mock((_command: string, _args?: unknown) => {});
mock.module(modules[0], () => ({
  ...originals[0],
  invoke: async (command: string, args?: unknown) => {
    calls(command, args);
    return answers[command]?.() ?? null;
  },
}));
const showError = mock((_title: string, _options?: { description: string }) => {});
mock.module(modules[1], () => ({ ...originals[1], toast: { error: showError } }));
// The real dialog needs a browser to open
const Pass = ({ children }: { children?: React.ReactNode }) => <>{children}</>;
function Dialog({ open, children }: { open: boolean; onOpenChange: (open: boolean) => void; children: React.ReactNode }) { return open ? <>{children}</> : null; }
mock.module(modules[2], () => ({ ...originals[2], Dialog, DialogContent: Pass, DialogHeader: Pass, DialogTitle: Pass, DialogDescription: Pass, DialogFooter: Pass }));
let platform: string;
mock.module(modules[3], () => ({ ...originals[3], usePlatform: () => platform }));
const { DataFolderRow } = await import('../../src/components/Settings/DataFolderRow');
const { DataPlaceNotice } = await import('../../src/components/DataPlaceNotice');

let view: ReactTestRenderer;
const show = (element: React.ReactElement) => act(async () => { view = create(element); });
const words = (node: ReactTestInstance | string): string => (typeof node === 'string' ? node : node.children.map(words).join(''));
const text = () => words(view.root);
const buttons = () => view.root.findAllByType('button').map(words);
const click = (label: string) => act(async () => { view.root.findAllByType('button').find((button) => words(button) === label)!.props.onClick(); });
const close = () => act(async () => { view.root.findByType(Dialog).props.onOpenChange(false); });
const named = (command: string) => calls.mock.calls.filter(([name]) => name === command).map(([, args]) => args);

const row = <DataFolderRow path="/data" onOpen={() => {}} />;
const place = (more: Partial<DataPlace> = {}) => { answers.get_data_place = (): DataPlace => ({ path: '/data', is_usual: true, former: null, is_former_other: false, ...more }); };
const proposal = (more: Partial<DataProposal> = {}): DataProposal => ({
  folder: '/Volumes/Disk/Meetily', to: '/Volumes/Disk/Meetily', from: '~/usual', is_usual: false, size: '4.2 GB', is_clone: false, open_by: null,
  here: { meetings: 1, dictations: 12 }, found: null, ...more,
});

beforeEach(() => {
  platform = 'macos';
  for (const name of Object.keys(answers)) delete answers[name];
  place();
  calls.mockClear();
  showError.mockClear();
});
afterEach(async () => { await act(async () => { view?.unmount(); }); });

test('nothing changes before the user has read what will happen', async () => {
  answers.choose_data_folder = () => proposal();
  await show(row);
  expect(buttons()).toEqual(['Change...', 'Open']);
  await click('Change...');
  for (const part of ['/Volumes/Disk/Meetily', '~/usual', '4.2 GB with 1 meeting and 12 dictations', 'restarts', 'takes some minutes', 'until you put it into the Trash', 'before you open Meetily']) expect(text()).toContain(part);
  expect(named('change_data_folder')).toEqual([]);
  await click('Cancel');
  expect(view.root.findByType(Dialog).props.open).toBe(false);
  expect(named('change_data_folder')).toEqual([]);

  await click('Change...');
  await click('Move and restart');
  expect(named('change_data_folder')).toEqual([{ folder: '/Volumes/Disk/Meetily', usesFound: false }]);
  // Meetily ends now
  expect(buttons()).toContain('Restarting...');
  await close();
  expect(view.root.findByType(Dialog).props.open).toBe(true);
});

test('data that is there is never put together with the own data', async () => {
  answers.choose_data_folder = () => proposal({ found: { meetings: 5, dictations: 1 } });
  await show(row);
  await click('Change...');
  expect(text()).toContain('5 meetings and 1 dictation');
  expect(text()).toContain('not put together');
  expect(buttons()).not.toContain('Move and restart');
  await click('Use and restart');
  expect(named('change_data_folder')).toEqual([{ folder: '/Volumes/Disk/Meetily', usesFound: true }]);
});

test('the user learns before the move that others can get at the data', async () => {
  const words = ['Other users of this Mac can get at your meetings there.', 'Ignore ownership on this volume', 'Sharing & Permissions'];
  for (const found of [null, { meetings: 3, dictations: 0 }]) {
    for (const [open_by, expected] of [['disk', [true, true, false]], ['folder', [true, false, true]], [null, [false, false, false]]] as const) {
      answers.choose_data_folder = () => proposal({ open_by, found });
      await show(row);
      await click('Change...');
      expect(words.map((part) => text().includes(part))).toEqual([...expected]);
      await act(async () => { view.unmount(); });
    }
  }
});

test('the way back is there only if the data is elsewhere', async () => {
  place({ is_usual: false, former: '~/usual (old data, 2026-12-29)' });
  answers.propose_usual_data_folder = () => proposal({ folder: '/usual', to: '~/usual', from: '/Volumes/Disk/Meetily', is_usual: true });
  await show(row);
  expect(buttons()).toEqual(['Show in Finder', 'Change...', 'Move back...', 'Open']);
  expect(text()).toContain('The data from before the move is still in ~/usual (old data, 2026-12-29)');
  await click('Move back...');
  expect(text()).toContain('Move the data back?');
  expect(text()).not.toContain('unplug');
  await click('Move and restart');
  expect(named('change_data_folder')).toEqual([{ folder: null, usesFound: false }]);
});

test('a folder that cannot be used is refused with the reason, and no choice is no error', async () => {
  await show(row);
  await click('Change...');
  expect(view.root.findAllByType(Dialog)).toHaveLength(0);
  expect(showError).not.toHaveBeenCalled();
  answers.choose_data_folder = () => { throw 'This folder is synchronised by Dropbox.'; };
  await click('Change...');
  expect(showError.mock.calls[0][1]!.description).toBe('This folder is synchronised by Dropbox.');
  expect(view.root.findAllByType(Dialog)).toHaveLength(0);
});

test('a refusal at the last moment stays in the dialog', async () => {
  answers.choose_data_folder = () => proposal();
  answers.change_data_folder = () => { throw 'A meeting is being recorded or saved.'; };
  await show(row);
  await click('Change...');
  await click('Move and restart');
  expect(words(view.root.findByProps({ role: 'alert' }))).toBe('A meeting is being recorded or saved.');
  expect(buttons()).toContain('Move and restart');
});

test('other systems only open the folder', async () => {
  platform = 'linux';
  await show(row);
  expect(buttons()).toEqual(['Open']);
  expect(calls).not.toHaveBeenCalled();
});

const news = (more: Partial<DataPlaceNews>) => {
  answers.get_data_place_news = (): DataPlaceNews => ({ is_done: true, kind: 'copy', place: '/Volumes/Disk/Meetily', kept: '~/usual (old data, 2026-12-29)', problem: null, ...more });
};

test('after a move the user learns where both folders are, until the message is closed', async () => {
  news({});
  await show(<DataPlaceNotice />);
  for (const part of ['The data has moved', '/Volumes/Disk/Meetily', '~/usual (old data, 2026-12-29)', 'put it into the Trash']) expect(text()).toContain(part);
  await click('Show the old folder');
  expect(named('show_former_data')).toHaveLength(1);
  expect(named('data_place_news_read')).toHaveLength(0);
  await click('OK');
  expect(named('data_place_news_read')).toHaveLength(1);
});

test('a move that has failed says why, and that nothing is lost', async () => {
  news({ is_done: false, place: '~/usual', kept: null, problem: 'There is not enough room on this disk.' });
  await show(<DataPlaceNotice />);
  for (const part of ['was not changed', 'still in ~/usual', 'There is not enough room on this disk.', 'nothing is lost']) expect(text()).toContain(part);
  expect(buttons()).toEqual(['OK']);
});

test('an empty folder is never shown without a word', async () => {
  news({ kind: 'empty', place: '~/usual', kept: '/Volumes/Disk/Meetily' });
  await show(<DataPlaceNotice />);
  // The settings do not open before the end of the setup
  for (const part of ['new, empty folder', 'could not be used: /Volumes/Disk/Meetily', 'They stay in it', 'finish the first setup, and then choose it']) expect(text()).toContain(part);
  expect(buttons()).toEqual(['OK']);
});

test('Rust gives what the page reads', async () => {
  const read = (path: string) => readFileSync(join(import.meta.dir, '../..', path), 'utf8');
  const [rust, page] = [read('src-tauri/src/data_place/commands.rs'), read('src/lib/dataPlace.ts')];
  const names = (text: string, start: string) => {
    expect(text).toContain(start);
    const inside = text.slice(text.indexOf(start) + start.length).split('}')[0];
    return [...inside.matchAll(/(?:^|[;{\n])\s*(\w+):/g)].map(([, name]) => name);
  };
  for (const [struct, type] of [['DataPlace', 'DataPlace'], ['Count', 'DataCount'], ['Proposal', 'DataProposal'], ['News', 'DataPlaceNews']]) {
    const given = names(rust, `pub struct ${struct} {`);
    expect(given.length).toBeGreaterThan(1);
    expect(names(page, `export interface ${type} {`)).toEqual(given);
  }
});

test('what was there before other data has its own words', async () => {
  place({ is_usual: false, former: '~/usual (old data, 2026-12-29)', is_former_other: true });
  await show(row);
  expect(text()).toContain('Other data of Meetily is in ~/usual (old data, 2026-12-29)');
  await click('Show in Finder');
  expect(named('show_former_data')).toHaveLength(1);
  answers.show_former_data = () => { throw 'The old folder is gone.'; };
  await click('Show in Finder');
  expect(showError.mock.calls[0][1]!.description).toBe('The old folder is gone.');
});

test('without news there is no message', async () => {
  await show(<DataPlaceNotice />);
  expect(view.toJSON()).toBeNull();
});
