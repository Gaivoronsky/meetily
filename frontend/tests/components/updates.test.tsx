import React from 'react';
import { afterAll, afterEach, beforeEach, expect, jest, mock, test } from 'bun:test';
import { act, create, type ReactTestInstance, type ReactTestRenderer } from 'react-test-renderer';
import type { Updates } from '../../src/hooks/useUpdates';

const modules = ['@tauri-apps/api/core', '@tauri-apps/api/event', 'sonner', '../../src/components/ui/dialog', '../../src/hooks/usePlatform'];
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
const handlers = new Map<string, Set<(event: { payload: unknown }) => void>>();
mock.module(modules[1], () => ({
  ...originals[1],
  listen: async (name: string, handler: (event: { payload: unknown }) => void) => {
    if (!handlers.has(name)) handlers.set(name, new Set());
    handlers.get(name)!.add(handler);
    return () => { handlers.get(name)!.delete(handler); };
  },
}));
const showError = mock((_title: string, _options?: { description: string }) => {});
mock.module(modules[2], () => ({ ...originals[2], toast: { error: showError } }));
// The real dialog needs a browser to open
const Pass = ({ children }: { children?: React.ReactNode }) => <>{children}</>;
function Dialog({ open, children }: { open: boolean; onOpenChange: (open: boolean) => void; children: React.ReactNode }) { return open ? <>{children}</> : null; }
mock.module(modules[3], () => ({ ...originals[3], Dialog, DialogContent: Pass, DialogHeader: Pass, DialogTitle: Pass, DialogDescription: Pass, DialogFooter: Pass }));
let platform: string;
mock.module(modules[4], () => ({ ...originals[4], usePlatform: () => platform }));
const { UpdateCard } = await import('../../src/components/Updates/UpdateCard');
const { UpdateSettings } = await import('../../src/components/Updates/UpdateSettings');
const { useUpdates } = await import('../../src/hooks/useUpdates');

let view: ReactTestRenderer;
let known: Updates | null;
const show = (element = <UpdateCard />) => act(async () => { view = create(element); });
const words = (node: ReactTestInstance | string): string => (typeof node === 'string' ? node : node.children.map(words).join(''));
const text = () => words(view.root);
const name = (button: ReactTestInstance) => button.props['aria-label'] ?? words(button);
const buttons = () => view.root.findAllByType('button').map(name);
const button = (label: string) => view.root.findAllByType('button').find((each) => name(each) === label)!;
const click = (label: string) => act(async () => { button(label).props.onClick(); });
const become = (next: Partial<Updates>) => { known = { ...known!, ...next }; return tell('updates-changed'); };
let page: EventTarget & { visibilityState: string };
const turn = (visibilityState: string) => act(async () => {
  page.visibilityState = visibilityState;
  page.dispatchEvent(new Event('visibilitychange'));
});
const tell = (event: string, payload: unknown = null) => act(async () => { for (const handler of [...handlers.get(event) ?? []]) handler({ payload }); });
const named = (command: string) => calls.mock.calls.filter(([each]) => each === command).map(([, args]) => args);
const Settings = () => <UpdateSettings {...useUpdates()} />;

const originalDocument = Object.getOwnPropertyDescriptor(globalThis, 'document');
beforeEach(() => {
  page = Object.assign(new EventTarget(), { visibilityState: 'visible' });
  Object.defineProperty(globalThis, 'document', { configurable: true, writable: true, value: page });
  platform = 'macos';
  known = { version: '0.8.0', looks: true, last_look: null, found: { version: '0.8.1', notes: '**Faster** start' }, is_in_place: false, is_put_away: false, installed: null };
  for (const name of Object.keys(answers)) delete answers[name];
  answers.get_updates = () => known;
  answers.get_update_readiness = () => ({ waits_for: null, problem: null });
  handlers.clear();
  calls.mockClear();
  showError.mockClear();
});
afterEach(async () => {
  await act(async () => { view?.unmount(); });
  jest.useRealTimers();
  if (originalDocument) Object.defineProperty(globalThis, 'document', originalDocument); else Reflect.deleteProperty(globalThis, 'document');
});

test('an app without updates shows nothing of them', async () => {
  known = null;
  for (const element of [<UpdateCard key="a" />, <Settings key="b" />]) {
    await show(element);
    expect(view.toJSON()).toBeNull();
    await act(async () => { view.unmount(); });
  }
  // Other systems have no such command
  calls.mockClear();
  platform = 'linux';
  await show();
  expect([view.toJSON(), calls.mock.calls]).toEqual([null, []]);
});

test('Tandem asks once whether it may look, and says what GitHub sees', async () => {
  for (const [label, enabled] of [['Look once a day', true], ['No', false]] as const) {
    known = { ...known!, looks: null, found: null };
    calls.mockClear();
    await show();
    expect(text()).toContain('GitHub sees your IP address, and nothing about you or your meetings.');
    expect(buttons()).toEqual(['Look once a day', 'No']);
    // Only the answer, and no look with it
    await click(label);
    expect(calls.mock.calls).toEqual([['get_updates', undefined], ['set_daily_look', { enabled }]]);
    await become({ looks: enabled });
    expect(view.toJSON()).toBeNull();
    await act(async () => { view.unmount(); });
  }
});

test('a new version is a row until it is put away, and the next one is there again', async () => {
  known = { ...known!, found: null };
  await show();
  expect(view.toJSON()).toBeNull();
  // Found while Home is open
  await become({ found: { version: '0.8.1', notes: '**Faster** start' } });
  expect(text()).toContain('Tandem 0.8.1 is out');
  expect(buttons()).toEqual(['What is new', 'Update...', 'Do not show this version any more']);
  expect(text()).not.toContain('Faster');
  await click('What is new');
  expect(words(view.root.findByType('strong'))).toBe('Faster');
  // The keyboard can scroll them
  expect(view.root.findByProps({ role: 'region' }).props).toMatchObject({ tabIndex: 0, 'aria-label': 'What is new' });
  await click('Do not show this version any more');
  expect(named('put_update_away')).toEqual([{ version: '0.8.1' }]);
  await become({ is_put_away: true });
  expect(view.toJSON()).toBeNull();
  await become({ found: { version: '0.8.2', notes: 'More' }, is_put_away: false });
  expect(text()).toContain('Tandem 0.8.2 is out');
  expect(text()).not.toContain('More');
  // Nothing has begun by itself
  expect(named('install_update')).toEqual([]);
});

test('the new version says once that it is there', async () => {
  known = { ...known!, version: '0.8.1', looks: null, found: null, installed: { version: '0.8.1', notes: 'Faster' } };
  await show();
  expect(text()).toContain('Tandem 0.8.1 is here');
  expect(text()).toContain('needs your permissions again');
  await click('Close');
  expect(named('update_news_read')).toHaveLength(1);
});

test('the notes are only text: no HTML, no pictures, and links open in the browser', async () => {
  const notes = '## New\n<script>alert(1)</script><img src="https://example.com/a.png">\n\n![spy](https://example.com/b.png)\n\n[site](https://example.com/c) [bad](javascript:alert(1)) [file](file:///etc/hosts) [plain](http://example.com/d)';
  known = { ...known!, found: { version: '0.8.1', notes } };
  await show();
  await click('What is new');
  for (const type of ['script', 'img', 'iframe']) expect(view.root.findAllByType(type as any)).toHaveLength(0);
  expect(JSON.stringify(view.toJSON())).not.toContain('.png');
  const links = view.root.findAllByType('a');
  expect(links.map(({ props }) => props.href)).toEqual(['https://example.com/c']);
  const preventDefault = mock(() => {});
  await act(async () => { links[0].props.onClick({ preventDefault }); });
  expect(preventDefault).toHaveBeenCalledTimes(1);
  expect(named('open_external_url')).toEqual([{ url: 'https://example.com/c' }]);
  expect(text()).toContain('bad');
});

test('the dialog says what happens, and waits for what goes on', async () => {
  jest.useFakeTimers();
  answers.get_update_readiness = () => ({ waits_for: 'Downloading a model', problem: null });
  await show();
  await click('Update...');
  for (const part of ['Update to Tandem 0.8.1', 'Faster start', 'Your meetings and settings stay', 'the microphone, the system audio and Accessibility', 'the calendars and Reminders if Tandem uses them', 'the screen if you draw on it', 'keychain']) expect(text()).toContain(part);
  expect(text()).toContain('This has to end first: Downloading a model.');
  expect(button('Update and restart').props.disabled).toBe(true);
  // It is done. Only the button is free then
  answers.get_update_readiness = () => ({ waits_for: null, problem: null });
  await act(async () => { jest.advanceTimersByTime(1000); });
  expect(text()).not.toContain('This has to end first');
  expect(button('Update and restart').props.disabled).toBe(false);
  expect(named('install_update')).toEqual([]);
  // Nobody asks any more when it is closed
  await click('Later');
  const before = named('get_update_readiness').length;
  await act(async () => { jest.advanceTimersByTime(5000); });
  expect(named('get_update_readiness')).toHaveLength(before);
});

test('nobody asks what goes on while the window is hidden', async () => {
  jest.useFakeTimers();
  await show();
  await click('Update...');
  const asked = () => named('get_update_readiness').length;
  await turn('hidden');
  const before = asked();
  await act(async () => { jest.advanceTimersByTime(60_000); });
  expect(asked()).toBe(before);
  // At once when it is seen again, and every second then
  await turn('visible');
  expect(asked()).toBe(before + 1);
  await act(async () => { jest.advanceTimersByTime(1000); });
  expect(asked()).toBe(before + 2);
});

test('a version that is in its place already says so', async () => {
  known = { ...known!, is_in_place: true };
  const says = 'It is in its place already, and comes the next time that Tandem opens.';
  await show(<Settings />);
  expect(text()).toContain(says);
  await act(async () => { view.unmount(); });
  await show();
  expect(text()).toContain(says);
  await click('Update...');
  expect(text()).toContain('With Update and restart it comes at once. Your meetings and settings stay.');
  expect(text()).not.toContain('downloads');
});

test('an app that cannot be replaced says what to do', async () => {
  answers.get_update_readiness = () => ({ waits_for: 'Writing a summary', problem: 'Drag it into the folder Applications.' });
  await show();
  await click('Update...');
  expect(text()).toContain('Drag it into the folder Applications.');
  expect(button('Update and restart').props.disabled).toBe(true);
  // And without that there is the download
  expect(text()).toContain('You can also download the new version yourself: open its page.');
  expect(text()).not.toContain('Tandem is as it was.');
});

/** Begins an update, whose answer comes later */
async function begin() {
  let [end, fail] = [(_isInstalled: boolean) => {}, (_reason: string) => {}];
  answers.install_update = () => new Promise<boolean>((resolve, reject) => { [end, fail] = [resolve, reject]; });
  await click('Update...');
  await click('Update and restart');
  return { end: (isInstalled: boolean) => act(async () => { end(isInstalled); }), fail: (reason: string) => act(async () => { fail(reason); }) };
}
const close = () => act(async () => { view.root.findByType(Dialog).props.onOpenChange(false); });
const isOpen = () => view.root.findByType(Dialog).props.open;

test('a download shows how far it is, can be cancelled, and then Tandem restarts', async () => {
  await show();
  const { end } = await begin();
  expect(named('install_update')).toEqual([{ version: '0.8.1' }]);
  expect([text().includes('Asking GitHub...'), buttons().includes('Later')]).toEqual([true, false]);
  await tell('update-progress', { done: 30_000_000, all: 120_000_000, is_replacing: false });
  expect(text()).toContain('Downloading 30 MB of 120 MB');
  expect(text()).toContain('25%');
  // Not by a click beside it
  await close();
  expect(isOpen()).toBe(true);
  await click('Cancel');
  expect(named('cancel_update')).toHaveLength(1);
  await end(false);
  expect(button('Update and restart').props.disabled).toBe(false);

  const second = await begin();
  await tell('update-progress', { done: 30_000_000, all: null, is_replacing: false });
  expect(text()).toContain('Downloading, 30 MB');
  await tell('update-progress', { done: 0, all: null, is_replacing: true });
  expect(text()).toContain('Copying the database');
  expect(button('Cancel').props.disabled).toBe(true);
  // The version that runs has nothing to tell any more
  await become({ found: null });
  await second.end(true);
  expect(text()).toContain('Tandem opens again in a moment');
});

test('a failure says why, and where the new version is', async () => {
  await show();
  const { fail } = await begin();
  // It was taken back, so the row goes
  await become({ found: null });
  await fail('There is no newer version any more.');
  expect(text()).toContain('There is no newer version any more.');
  expect(text()).toContain('Tandem is as it was.');
  await click('open its page');
  expect(named('open_external_url')).toEqual([{ url: 'https://github.com/Gaivoronsky/tandem/releases/tag/v0.8.1' }]);
  await click('Later');
  expect([isOpen(), text()]).toEqual([false, '']);
  // What is in the memory goes
  expect(named('cancel_update')).toHaveLength(1);
});

test('an update does not go on without its dialog', async () => {
  await show();
  await begin();
  expect(named('cancel_update')).toEqual([]);
  // For example because a recording was started with a key
  await act(async () => { view.unmount(); });
  expect(named('cancel_update')).toHaveLength(1);
});

test('what was downloaded does not stay in the memory without the dialog', async () => {
  await show();
  const { end } = await begin();
  // Something has begun during the download
  await end(false);
  expect(named('cancel_update')).toEqual([]);
  await act(async () => { view.unmount(); });
  expect(named('cancel_update')).toHaveLength(1);
  // A card without a dialog has nothing to cancel
  await show();
  await act(async () => { view.unmount(); });
  expect(named('cancel_update')).toHaveLength(1);
});

test('the settings have the switch, the version and a look by hand', async () => {
  known = { ...known!, looks: null, found: null };
  await show(<Settings />);
  const turn = () => view.root.findByProps({ id: 'daily-look', role: 'switch' }).props;
  expect(turn()['aria-checked']).toBe(false);
  await act(async () => { view.root.findByProps({ id: 'daily-look' }).props.onCheckedChange(true); });
  expect(named('set_daily_look')).toEqual([{ enabled: true }]);
  await become({ looks: true });
  expect(turn()['aria-checked']).toBe(true);
  expect(text()).toContain('Version 0.8.0');
  expect(text()).toContain('has not looked for a new version yet');

  answers.look_for_update = () => { known = { ...known!, last_look: Date.now() / 1000 }; };
  await click('Check now');
  await tell('updates-changed');
  expect(text()).toContain('Last look: Today, ');
  expect(text()).toContain('There is no newer version.');
  answers.look_for_update = () => { throw 'The connection to GitHub has failed.'; };
  await click('Check now');
  expect(text()).toContain('The connection to GitHub has failed.');
  expect(text()).not.toContain('There is no newer version.');

  // The answer comes before the event that tells what was found, and is never a wrong one
  const found = { version: '0.8.1', notes: '' };
  const said: string[] = [];
  answers.look_for_update = () => { known = { ...known!, found }; };
  answers.get_updates = () => { said.push(text()); return known; };
  await click('Check now');
  expect(said.join()).not.toContain('There is no newer version.');
  expect(words(view.root.findByProps({ role: 'status' }))).toContain('Tandem 0.8.1 is out.');

  // Also one that Home does not show any more
  await become({ found, is_put_away: true });
  expect(text()).toContain('Tandem 0.8.1 is out');
  await click('Update...');
  expect(text()).toContain('Nobody has written what is new.');
});

test('what cannot be loaded says so, and a change that fails too', async () => {
  answers.get_updates = () => { throw 'Disk is gone'; };
  await show(<Settings />);
  expect(text()).toContain('Disk is gone');
  answers.get_updates = () => known;
  await click('Try again');
  expect(text()).toContain('Version 0.8.0');
  answers.set_daily_look = () => { throw 'Disk is full'; };
  await act(async () => { view.root.findByProps({ id: 'daily-look' }).props.onCheckedChange(false); });
  expect(showError).toHaveBeenCalledWith('Could not change the setting', { description: 'Disk is full' });
});
