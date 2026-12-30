import React from 'react';
import { afterAll, afterEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
import type { MeetingCard } from '../../src/hooks/useMeetingCards';

const modules = ['@tauri-apps/api/core', '../../src/hooks/usePlatform', '../../src/hooks/useMeetingCards', 'next/link', '../../src/components/ui/dropdown-menu'];
const originals = await Promise.all(modules.map(async (name) => ({ ...await import(name) })));
afterAll(() => { modules.forEach((name, index) => mock.module(name, () => originals[index])); });

/** The icons that the system has not given yet, by bundle identifier */
const waiting = new Map<string, (icon: string | null) => void>();
const invoke = (command: string, args?: Record<string, any>) => (
  command === 'get_program_icon' ? new Promise((resolve) => { waiting.set(args!.id, resolve); }) : Promise.resolve(null)
);
mock.module(modules[0], () => ({ ...originals[0], invoke }));
mock.module(modules[1], () => ({ ...originals[1], usePlatform: () => 'macos' }));
mock.module(modules[2], () => ({ ...originals[2], useMeetingCards: () => ({ cards: null }) }));
mock.module(modules[3], () => ({ default: (props: React.ComponentProps<'a'>) => <a {...props} /> }));
// The real menu needs a browser
const Pass = ({ children }: { children?: React.ReactNode }) => <>{children}</>;
const Nothing = () => null;
mock.module(modules[4], () => ({ ...originals[4], DropdownMenu: Pass, DropdownMenuTrigger: Pass, DropdownMenuContent: Nothing }));
const { MeetingProgram } = await import('../../src/components/Meetings/MeetingProgram');
const { MeetingRow } = await import('../../src/components/Meetings/MeetingRow');
const { MeetingsTimeline } = await import('../../src/components/Meetings/MeetingsTimeline');
const { MeetingHeader } = await import('../../src/components/MeetingDetails/MeetingHeader');

const started = '2026-12-15T12:00:00Z';
const card = (program: MeetingCard['program']): MeetingCard => (
  { id: 'm', title: 'Weekly', started, seconds: 120, speakers: [], excerpt: 'All is well.', template: null, attendees: [], program }
);
const nothing = () => {};
const places: Record<string, (program: MeetingCard['program'], query?: string) => React.ReactElement> = {
  home: (program) => <MeetingRow card={card(program)} onOpen={nothing} />,
  list: (program, query = '') => <MeetingsTimeline cards={[card(program)]} query={query} matches={new Map()} onOpen={nothing} onRename={nothing} onDelete={nothing} />,
  meeting: (program) => <MeetingHeader meeting={{ id: 'm', created_at: started, program: program ?? undefined }} title="Weekly" onRename={async () => {}} speakers={[]}>{null}</MeetingHeader>,
};
let view: ReactTestRenderer;
const show = (element: React.ReactElement) => act(async () => { view = create(element); });
afterEach(async () => { await act(async () => { view?.unmount(); }); });

const words = (node: any): string => (typeof node === 'string' ? node : Array.isArray(node) ? node.map(words).join('') : node ? words(node.children) : '');
const text = () => words(view.toJSON());
const icon = () => view.root.findByType(MeetingProgram).find(({ type }) => type === 'svg' || type === 'img');

for (const [place, element] of Object.entries(places)) {
  test(`${place}: the program has its icon and its name, and nothing moves when the icon comes`, async () => {
    const id = `com.example.${place}`;
    await show(element({ id, name: 'Zoom' }));
    expect(icon().type).toBe('svg');
    const size = 'size-3.5 shrink-0';
    expect(icon().props.className).toContain(size);
    await act(async () => { waiting.get(id)!('AAAA'); });
    expect([icon().type, icon().props.className]).toEqual(['img', size]);
  });

  test(`${place}: a program that is not installed any more keeps its name, and without one there is no sign of it`, async () => {
    const id = `com.example.gone.${place}`;
    await show(element({ id, name: 'Old Talk' }));
    await act(async () => { waiting.get(id)!(null); });
    expect(icon().type).toBe('svg');
    const withProgram = text();
    await act(async () => { view.unmount(); });
    await show(element(null));
    // The dot belongs to the program too
    expect(text()).toBe(withProgram.replace(place === 'list' ? 'Old Talk' : 'Old Talk·', ''));
  });
}

test('the name stands before the time', async () => {
  for (const place of ['home', 'meeting']) {
    await show(places[place]({ id: 'com.example.order', name: 'Zoom' }));
    expect(text()).toMatch(/^Weekly.*Zoom·[^·]*\d:\d\d/);
    await act(async () => { view.unmount(); });
  }
});

test('a search marks the name by which a meeting was found', async () => {
  await show(places.list({ id: 'com.example.search', name: 'Zoom' }, 'zoo'));
  expect(view.root.findAllByType('mark').map(words as any)).toEqual(['Zoo']);
});
