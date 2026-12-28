import React from 'react';
import { afterAll, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const originalCore = { ...await import('@tauri-apps/api/core') };
const originalToast = { ...await import('sonner') };
afterAll(() => {
  mock.module('@tauri-apps/api/core', () => originalCore);
  mock.module('sonner', () => originalToast);
});

let fail: string | null;
const invoke = mock(async (command: string, _args?: unknown): Promise<unknown> => {
  if (command === fail) throw 'Disk is full';
  return command === 'get_claude_access' ? { enabled: false, claude_code_command: 'claude mcp add meetily' } : null;
});
const showError = mock((_title: string, _options?: unknown) => {});
mock.module('@tauri-apps/api/core', () => ({ ...originalCore, invoke }));
mock.module('sonner', () => ({ ...originalToast, toast: { error: showError } }));
const { ClaudeSettings } = await import('../../src/components/ClaudeSettings');

let view: ReactTestRenderer;
const text = () => JSON.stringify(view.toJSON());
const allow = () => view.root.findByProps({ 'aria-label': 'Let Claude Read Meetings', role: 'switch' });
beforeEach(async () => {
  fail = null;
  invoke.mockClear();
  showError.mockClear();
  await act(async () => { view = create(<ClaudeSettings />); });
});

test('ways to connect appear only after access is allowed', async () => {
  expect(text()).not.toContain('claude mcp add');
  await act(async () => { view.root.findByProps({ 'aria-label': 'Let Claude Read Meetings' }).props.onCheckedChange(true); });
  expect(invoke).toHaveBeenLastCalledWith('set_claude_access', { enabled: true });
  expect(text()).toContain('claude mcp add meetily');
  expect(allow().props['aria-checked']).toBe(true);
});

test('access stays off if the choice cannot be saved', async () => {
  fail = 'set_claude_access';
  await act(async () => { view.root.findByProps({ 'aria-label': 'Let Claude Read Meetings' }).props.onCheckedChange(true); });
  expect(allow().props['aria-checked']).toBe(false);
  expect(showError).toHaveBeenCalledTimes(1);
});
