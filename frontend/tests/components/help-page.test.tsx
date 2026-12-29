import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const modules = ['next/navigation', 'next/link', '@tauri-apps/api/core', '../../src/hooks/usePlatform'];
const originals = await Promise.all(modules.map(async (name) => ({ ...await import(name) })));
const originalDocument = Object.getOwnPropertyDescriptor(globalThis, 'document');
afterAll(() => { modules.forEach((name, index) => mock.module(name, () => originals[index])); });

let address: string;
let platform: string;
let documents: Record<string, string>;
const opened = mock((_url: string) => {});
const scrolled = mock((_id: string) => {});
mock.module(modules[0], () => ({ ...originals[0], useRouter: () => ({ back() {}, push() {} }), useSearchParams: () => new URLSearchParams(address) }));
mock.module(modules[1], () => ({ ...originals[1], default: ({ children, ...props }: React.ComponentProps<'a'>) => <a {...props}>{children}</a> }));
mock.module(modules[2], () => ({
  ...originals[2],
  invoke: async (command: string, args: { document: string; url: string }) => {
    if (command === 'open_external_url') return opened(args.url);
    if (!documents[args.document]) throw 'There is no such topic.';
    return documents[args.document];
  },
}));
mock.module(modules[3], () => ({ ...originals[3], usePlatform: () => platform }));
const { default: HelpPage } = await import('../../src/app/feedback/page');

let view: ReactTestRenderer;
const show = (next: string) => act(async () => { address = next; view = create(<HelpPage />); });
const links = () => view.root.findAllByType('a');
const link = (name: string) => links().find((node) => [node.props.children].flat().join('') === name)!;
const event = { preventDefault() {} };

beforeEach(() => {
  platform = 'macos';
  documents = { CALLS: '# Calls\n\n## Use\nSee [the calendar](#calendar), [notes](MEETINGS.md#your-notes), [the code](../frontend/src/lib/time.ts) and [Zoom](https://zoom.us/).\n\n## Calendar\nMore' };
  opened.mockClear();
  scrolled.mockClear();
  Object.defineProperty(globalThis, 'document', { configurable: true, value: { getElementById: (id: string) => ({ scrollIntoView: () => scrolled(id) }) } });
});
afterEach(async () => {
  await act(async () => { view.unmount(); });
  if (originalDocument) Object.defineProperty(globalThis, 'document', originalDocument); else Reflect.deleteProperty(globalThis, 'document');
});

test('the help has instructions, and reports have a part of their own', async () => {
  await show('');
  expect(links().map(({ props }) => props.href)).toContain('/feedback?topic=DICTATION');
  expect(scrolled).not.toHaveBeenCalled();
  await act(async () => { view.unmount(); });
  await show('part=report');
  expect(scrolled.mock.calls).toEqual([['report']]);
});

test('other systems see only what they have', async () => {
  platform = 'windows';
  await show('');
  const topics = links().map(({ props }) => props.href);
  expect(topics).toContain('/feedback?topic=MEETINGS');
  expect(topics).not.toContain('/feedback?topic=DICTATION');
});

test('the links of a document stay in the help, except for sites', async () => {
  await show('topic=CALLS&part=calendar');
  expect(scrolled.mock.calls).toEqual([['calendar']]);
  expect(view.root.findAllByType('h2').map(({ props }) => props.id)).toEqual(['use', 'calendar']);
  link('the calendar').props.onClick(event);
  expect(scrolled.mock.calls).toHaveLength(2);
  expect(link('notes').props.href).toBe('/feedback?topic=MEETINGS&part=your-notes');
  expect(link('the code')).toBeUndefined();
  expect(JSON.stringify(view.toJSON())).toContain('the code');
  await act(async () => { link('Zoom').props.onClick(event); });
  expect(opened.mock.calls).toEqual([['https://zoom.us/']]);
});

test('a document that is not there says so', async () => {
  documents = {};
  await show('topic=CALLS');
  expect(JSON.stringify(view.toJSON())).toContain('There is no such topic.');
});
