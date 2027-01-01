import React from 'react';
import { afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
import { MeetingDetailsSplitView, type MeetingSide } from '../../src/components/MeetingDetails/MeetingDetailsSplitView';

const KEY = 'tandem.meetingDetails.sideRatio';
const stored = new Map<string, string>();
// What the test renderer lacks of a browser
const globals = {
  localStorage: { getItem: (key: string) => stored.get(key) ?? null, setItem: (key: string, value: string) => { stored.set(key, value); } },
  requestAnimationFrame: () => 0,
  cancelAnimationFrame: () => {},
};
const originals = Object.keys(globals).map((name) => [name, Object.getOwnPropertyDescriptor(globalThis, name)] as const);
let view: ReactTestRenderer | undefined;
beforeEach(() => {
  stored.clear();
  for (const [name, value] of Object.entries(globals)) Object.defineProperty(globalThis, name, { configurable: true, value });
});
afterEach(() => {
  act(() => view!.unmount());
  view = undefined;
  for (const [name, original] of originals) {
    if (original) Object.defineProperty(globalThis, name, original);
    else Reflect.deleteProperty(globalThis, name);
  }
});

let mounts = 0;
const Part = ({ name }: { name: string }) => {
  React.useEffect(() => { mounts += 1; }, []);
  return <output>{name}</output>;
};
let playerMounts = 0;
const Player = () => {
  React.useEffect(() => { playerMounts += 1; }, []);
  return <audio />;
};
const onClose = mock(() => {});
const element = (width: number, side: MeetingSide | null) => (
  <MeetingDetailsSplitView
    width={width} side={side} onClose={onClose}
    summary={<Part name="summary" />} summaryToolbar={<Part name="toolbar" />} notes={<Part name="notes" />}
    notesReaders={<Part name="readers" />} notesToolbar={<Part name="copy" />}
    tasks={<Part name="tasks" />} tasksToolbar={<Part name="find" />}
    transcript={<Part name="transcript" />} transcriptToolbar={null} player={<Player />}
  />
);
const show = (...args: Parameters<typeof element>) => act(async () => {
  if (view) view.update(element(...args)); else view = create(element(...args));
});
const shown = () => view!.root.findAllByType('output').filter((node) => {
  for (let parent = node.parent; parent; parent = parent.parent) {
    if (typeof parent.type === 'string' && String(parent.props.className).split(' ').includes('hidden')) return false;
  }
  return true;
}).map(({ props }) => props.children);
const separator = () => view!.root.findByProps({ role: 'separator' });
const press = (key: string) => act(async () => { separator().props.onKeyDown({ key, preventDefault() {} }); });

test('a wide page opens the summary, the notes or the tasks beside the transcript, a narrow one in its place, and nothing is mounted again', async () => {
  mounts = 0;
  await show(900, null);
  expect(shown()).toEqual(['transcript']);
  expect(view!.root.findAllByProps({ role: 'separator' })).toEqual([]);
  await show(900, 'summary');
  expect(shown()).toEqual(['transcript', 'toolbar', 'summary']);
  await show(900, 'notes');
  expect(shown()).toEqual(['transcript', 'readers', 'copy', 'notes']);
  await show(660, 'notes');
  expect(shown()).toEqual(['readers', 'copy', 'notes']);
  await show(660, 'summary');
  expect(shown()).toEqual(['toolbar', 'summary']);
  await show(660, null);
  expect(shown()).toEqual(['transcript']);
  // The buttons of the notes and of the tasks hold nothing, so they come and go
  expect(mounts).toBe(7);
  await show(900, 'tasks');
  expect(shown()).toEqual(['transcript', 'find', 'tasks']);
  expect(mounts).toBe(8);
});

test('what is open says how it is called and can be closed there', async () => {
  await show(900, 'notes');
  const close = () => view!.root.findAll(({ type, props }) => type === 'button' && props.title === 'Close')[0].props;
  expect(close()['aria-label']).toBe('Close the notes');
  await show(900, 'tasks');
  expect([close()['aria-label'], separator().props['aria-valuetext']]).toEqual(['Close the tasks', 'Tasks 53 percent']);
  await show(900, 'summary');
  expect(view!.root.findAllByType('h2').map(({ props }) => props.children)).toEqual(['Transcript', 'Summary']);
  onClose.mockClear();
  close().onClick();
  expect(onClose).toHaveBeenCalledTimes(1);
});

test('the player is over the transcript and never over what is beside it, and plays on when that comes and goes', async () => {
  playerMounts = 0;
  const right = () => view!.root.findByType('audio').parent!.parent!.props.style.right;
  await show(1000, null);
  expect(right()).toBe(0);
  await show(1000, 'summary');
  expect(right()).toBe('48%');
  await press('ArrowLeft');
  expect(right()).toBe('53%');
  await show(660, 'summary');
  expect(right()).toBe(0);
  await show(1000, 'notes');
  expect(right()).toBe('53%');
  expect(playerMounts).toBe(1);
});

test('the arrows move the divider, both parts keep their room, and the width stays for the next meeting', async () => {
  await show(1000, 'summary');
  expect(separator().props['aria-valuenow']).toBe(48);
  await press('ArrowRight');
  await press('ArrowRight');
  expect(separator().props['aria-valuenow']).toBe(40);
  expect(stored.get(KEY)).toBe('0.4');
  await press('End');
  await press('ArrowLeft');
  expect(separator().props['aria-valuenow']).toBe(64);
  act(() => view!.unmount());
  view = undefined;
  await show(1000, 'notes');
  expect(separator().props['aria-valuenow']).toBe(64);
  // The narrowest page with both
  await show(760, 'notes');
  expect(separator().props['aria-valuenow']).toBe(53);
});
