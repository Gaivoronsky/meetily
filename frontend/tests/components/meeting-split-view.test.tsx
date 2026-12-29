import React from 'react';
import { afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
import { MeetingDetailsSplitView, type MeetingDetailsTab } from '../../src/components/MeetingDetails/MeetingDetailsSplitView';

const KEY = 'meetily.meetingDetails.transcriptPaneRatio';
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
const onTabChange = mock((_tab: MeetingDetailsTab) => {});
const element = (width: number, activeTab: MeetingDetailsTab, isTranscriptOpen = true) => (
  <MeetingDetailsSplitView
    width={width} isWide={width >= 760} isTranscriptOpen={isTranscriptOpen} activeTab={activeTab} onTabChange={onTabChange}
    summary={<Part name="summary" />} summaryToolbar={null} notes={<Part name="notes" />}
    transcript={<Part name="transcript" />} transcriptToolbar={<nav />} player={<Player />}
  />
);
const show = (...args: Parameters<typeof element>) => act(async () => {
  if (view) view.update(element(...args)); else view = create(element(...args));
});
const tabs = () => view!.root.findAll((node) => node.type === 'button' && node.props.role === 'tab')
  .map(({ props }) => `${props.children}${props['aria-selected'] ? '*' : ''}`);
const shown = () => view!.root.findAllByType('output').filter((node) => {
  for (let parent = node.parent; parent; parent = parent.parent) {
    if (typeof parent.type === 'string' && String(parent.props.className).split(' ').includes('hidden')) return false;
  }
  return true;
}).map(({ props }) => props.children);
const separator = () => view!.root.findByProps({ role: 'separator' });
const press = (key: string) => act(async () => { separator().props.onKeyDown({ key, preventDefault() {} }); });

test('a wide page shows the transcript next to a tab, a narrow one makes it a tab, and nothing is mounted again', async () => {
  await show(900, 'transcript');
  expect(tabs()).toEqual(['Summary*', 'Notes']);
  expect(shown()).toEqual(['summary', 'transcript']);
  await show(900, 'notes');
  expect(shown()).toEqual(['notes', 'transcript']);
  await show(900, 'notes', false);
  expect(shown()).toEqual(['notes']);
  await show(660, 'transcript', false);
  expect(tabs()).toEqual(['Summary', 'Notes', 'Transcript*']);
  expect(shown()).toEqual(['transcript']);
  expect(mounts).toBe(3);
});

test('the player is over the summary and never over a transcript beside it, and plays on when that comes and goes', async () => {
  playerMounts = 0;
  const right = () => view!.root.findByType('audio').parent!.parent!.props.style.right;
  await show(900, 'summary');
  expect(right()).toBe('40%');
  await press('ArrowLeft');
  expect(right()).toBe('45%');
  await show(900, 'summary', false);
  expect(right()).toBe(0);
  await show(660, 'transcript');
  expect(right()).toBe(0);
  await show(900, 'notes');
  expect(right()).toBe('45%');
  expect(playerMounts).toBe(1);
});

test('the buttons of the transcript are there once whenever it is shown', async () => {
  const count = async (...args: Parameters<typeof element>) => {
    await show(...args);
    return view!.root.findAllByType('nav').length;
  };
  expect(await count(900, 'notes')).toBe(1);
  expect(await count(900, 'transcript', false)).toBe(0);
  expect(await count(660, 'transcript')).toBe(1);
  expect(await count(660, 'summary')).toBe(0);
});

test('the transcript is about 360 px wide until the divider is moved, and the arrows move the divider', async () => {
  await show(900, 'summary');
  expect(separator().props['aria-valuenow']).toBe(40);
  await press('ArrowLeft');
  expect(separator().props['aria-valuenow']).toBe(45);
  await press('ArrowRight');
  await press('ArrowRight');
  expect(separator().props['aria-valuenow']).toBe(35);
  expect(Number(stored.get(KEY))).toBeCloseTo(0.35);
  await press('End');
  await press('ArrowLeft');
  expect(separator().props['aria-valuenow']).toBe(50);
  await press('Home');
  expect(stored.get(KEY)).toBe('0.3');
});
