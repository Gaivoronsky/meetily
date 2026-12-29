import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
import type { Dictation } from '../../src/lib/dictation';

const modules = ['@tauri-apps/api/core', '@tauri-apps/api/event', '../../src/contexts/DictationContext', '../../src/components/Dictation/DictationCard'];
const originals = await Promise.all(modules.map(async (name) => ({ ...await import(name) })));
afterAll(() => { modules.forEach((name, index) => mock.module(name, () => originals[index])); });

const handlers = new Map<string, Set<(event: { payload: unknown }) => void>>();
let running: unknown;
let stored: Dictation[];
/** The list waits for this */
let database: Promise<void>;
mock.module('@tauri-apps/api/core', () => ({
  ...originals[0],
  invoke: async (command: string) => {
    if (command === 'get_live_dictation') return running;
    if (command === 'list_dictations') {
      await database;
      return stored;
    }
    return null;
  },
}));
mock.module('@tauri-apps/api/event', () => ({
  ...originals[1],
  listen: async (name: string, handler: (event: { payload: unknown }) => void) => {
    handlers.set(name, (handlers.get(name) ?? new Set()).add(handler));
    return () => { handlers.get(name)!.delete(handler); };
  },
}));
const overview = { supported: true, trusted: true, settings: { shortcut: 'alt+Space', push_to_talk: null, mouse_button: null }, modes: { active: 'a', modes: [] } };
mock.module('../../src/contexts/DictationContext', () => ({ ...originals[2], useDictation: () => ({ overview, error: null }) }));
mock.module('../../src/components/Dictation/DictationCard', () => ({ ...originals[3], DictationCard: ({ dictation }: { dictation: Dictation }) => <li>{dictation.raw_text}</li> }));
const { Dictations } = await import('../../src/components/Dictation/Dictations');
const { SlowConnection } = await import('../../src/components/Dictation/SlowConnection');

const LISTENING = { listening: { mode_name: 'Message', app_id: null, app_name: 'Mail' }, slow: null };
const NOTHING = { listening: null, slow: null };
let view: ReactTestRenderer;
const text = () => JSON.stringify(view.toJSON());
const show = (page: React.ReactElement) => act(async () => { view = create(page); });
const tell = (payload: unknown) => act(async () => { handlers.get('live-dictation')?.forEach((handler) => handler({ payload })); });

beforeEach(() => {
  handlers.clear();
  running = NOTHING;
  stored = [];
  database = Promise.resolve();
});
afterEach(async () => { await act(async () => { view.unmount(); }); });

test('a dictation stands in the list while it is spoken, until its own row is there', async () => {
  await show(<Dictations />);
  expect(text()).toContain('No dictations yet');
  await tell(LISTENING);
  expect(text()).toContain('Listening...');
  expect(text()).toContain('Mail');
  expect(text()).not.toContain('No dictations yet');
  // The database takes a moment
  let answer = () => {};
  database = new Promise((done) => { answer = done; });
  stored = [{ id: 'one', created_at: new Date().toISOString(), raw_text: 'The new row' } as Dictation];
  await tell(NOTHING);
  expect(text()).toContain('Listening...');
  await act(async () => { answer(); });
  expect(text()).toContain('The new row');
  expect(text()).not.toContain('Listening...');
});

test('the next dictation is not taken away by the end of the last one', async () => {
  await show(<Dictations />);
  await tell(LISTENING);
  let answer = () => {};
  database = new Promise((done) => { answer = done; });
  await tell(NOTHING);
  await tell({ ...LISTENING, listening: { ...LISTENING.listening, app_name: 'Notes' } });
  await act(async () => { answer(); });
  expect(text()).toContain('Notes');
});

test('a page that opens in the middle of a dictation shows it, and a search does not', async () => {
  running = LISTENING;
  await show(<Dictations />);
  expect(text()).toContain('Listening...');
  stored = [{ id: 'one', created_at: new Date().toISOString(), raw_text: 'budget' } as Dictation];
  await act(async () => { handlers.get('dictations-changed')?.forEach((handler) => handler({ payload: null })); });
  await act(async () => { view.root.findAll((node) => node.type === 'button' && node.props.title === 'Search dictations')[0].props.onClick(); });
  await act(async () => { view.root.findByType('input').props.onChange({ target: { value: 'budget' } }); });
  await act(async () => { await new Promise((done) => setTimeout(done, 200)); });
  expect(text()).toContain('budget');
  expect(text()).not.toContain('Listening...');
});

test('Home names a company that does not answer, only as long as it does not', async () => {
  await show(<SlowConnection />);
  expect(view.toJSON()).toBeNull();
  await tell({ listening: null, slow: 'Deepgram' });
  expect(text()).toContain('Slow connection to ');
  expect(text()).toContain('Deepgram');
  await tell(NOTHING);
  expect(view.toJSON()).toBeNull();
});
