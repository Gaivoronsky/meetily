import React from 'react';
import { afterAll, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const originalCore = { ...await import('@tauri-apps/api/core') };
afterAll(() => { mock.module('@tauri-apps/api/core', () => originalCore); });

let status: { installed: boolean; signed_in: boolean; version: string | null } | null;
const invoke = mock(async () => {
  if (!status) throw 'Unavailable';
  return status;
});
mock.module('@tauri-apps/api/core', () => ({ ...originalCore, invoke }));
const { ClaudeCodeStatus } = await import('../../src/components/ClaudeCodeStatus');

async function show(): Promise<ReactTestRenderer> {
  let view!: ReactTestRenderer;
  await act(async () => { view = create(<ClaudeCodeStatus />); });
  return view;
}
const text = (view: ReactTestRenderer) => JSON.stringify(view.toJSON());

test('says what is missing, and checks again after the user fixed it', async () => {
  status = { installed: false, signed_in: false, version: null };
  const view = await show();
  expect(text(view)).toContain('not installed');

  status = { installed: true, signed_in: false, version: '2.1.358' };
  await act(async () => { view.root.findByType('button').props.onClick(); });
  expect(text(view)).toContain('not signed in');

  status = { installed: true, signed_in: true, version: '2.1.358' };
  await act(async () => { view.root.findByType('button').props.onClick(); });
  expect(text(view)).toContain('Claude Code 2.1.358 is ready.');
  expect(view.root.findAllByType('button')).toHaveLength(0);
});

test('says where transcripts go even before the check is finished', () => {
  status = { installed: true, signed_in: true, version: '2.1.358' };
  let view!: ReactTestRenderer;
  act(() => { view = create(<ClaudeCodeStatus />); });
  expect(text(view)).toContain('Checking Claude Code');
  expect(text(view)).toContain('Transcripts are sent to Anthropic');
});

test('a failed check is not reported as ready', async () => {
  status = null;
  expect(text(await show())).toContain('not installed');
});
