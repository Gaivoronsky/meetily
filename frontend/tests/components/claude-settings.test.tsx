import React from 'react';
import { afterAll, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const originalCore = { ...await import('@tauri-apps/api/core') };
const originalEvent = { ...await import('@tauri-apps/api/event') };
const originalToast = { ...await import('sonner') };
afterAll(() => {
  mock.module('@tauri-apps/api/core', () => originalCore);
  mock.module('@tauri-apps/api/event', () => originalEvent);
  mock.module('sonner', () => originalToast);
});

let fail: string | null;
let model: { provider: string; model: string; whisperModel: string; apiKey: string | null };
const invoke = mock(async (command: string, _args?: unknown): Promise<unknown> => {
  if (command === fail) throw 'Disk is full';
  if (command === 'api_get_model_config') return model;
  if (command === 'get_agent_status') return [];
  return command === 'get_claude_access' ? { enabled: false, claude_code_command: 'claude mcp add meetily' } : null;
});
const emit = mock(async (_event: string, _payload?: unknown) => {});
const showError = mock((_title: string, _options?: unknown) => {});
mock.module('@tauri-apps/api/core', () => ({ ...originalCore, invoke }));
mock.module('@tauri-apps/api/event', () => ({ ...originalEvent, emit }));
mock.module('sonner', () => ({ ...originalToast, toast: { error: showError, success: () => {} } }));
const { ClaudeSettings } = await import('../../src/components/ClaudeSettings');
const { ClaudeSummarySettings } = await import('../../src/components/ClaudeSummarySettings');
const { Select } = await import('../../src/components/ui/select');

let view: ReactTestRenderer;
const text = () => JSON.stringify(view.toJSON());
const allow = () => view.root.findByProps({ id: 'claude-access', role: 'switch' });
beforeEach(async () => {
  fail = null;
  model = { provider: 'openai', model: 'gpt', whisperModel: 'base', apiKey: 'secret' };
  emit.mockClear();
  invoke.mockClear();
  showError.mockClear();
  await act(async () => { view = create(<ClaudeSettings />); });
});

test('ways to connect appear only after access is allowed', async () => {
  expect(text()).not.toContain('claude mcp add');
  await act(async () => { view.root.findByProps({ id: 'claude-access' }).props.onCheckedChange(true); });
  expect(invoke).toHaveBeenLastCalledWith('set_claude_access', { enabled: true });
  expect(text()).toContain('claude mcp add meetily');
  expect(allow().props['aria-checked']).toBe(true);
});

test('access stays off if the choice cannot be saved', async () => {
  fail = 'set_claude_access';
  await act(async () => { view.root.findByProps({ id: 'claude-access' }).props.onCheckedChange(true); });
  expect(allow().props['aria-checked']).toBe(false);
  expect(showError).toHaveBeenCalledTimes(1);
});

const useForSummaries = () => view.root.findAll((node) =>
  node.type === 'button' && node.props.children === 'Use for summaries');

test('Claude becomes the summary model in one click, and its model can be changed', async () => {
  await act(async () => { useForSummaries()[0].props.onClick(); });
  expect(invoke).toHaveBeenCalledWith('api_save_model_config', {
    provider: 'claude-code', model: 'opus', whisperModel: 'base', apiKey: null, ollamaEndpoint: null,
  });
  // The open pages learn about it, and the key of the previous provider stays with that provider
  expect(emit).toHaveBeenLastCalledWith('model-config-updated',
    { provider: 'claude-code', model: 'opus', whisperModel: 'base', apiKey: null });
  expect(useForSummaries()).toHaveLength(0);

  await act(async () => { view.root.findByType(Select).props.onValueChange('haiku'); });
  expect(emit.mock.calls.at(-1)?.[1]).toMatchObject({ provider: 'claude-code', model: 'haiku' });
  expect(view.root.findByType(Select).props.value).toBe('haiku');
});

test('the previous summary model stays if the choice cannot be saved', async () => {
  fail = 'api_save_model_config';
  await act(async () => { useForSummaries()[0].props.onClick(); });
  expect(useForSummaries()).toHaveLength(1);
  expect(emit).not.toHaveBeenCalled();
  expect(showError).toHaveBeenCalledTimes(1);
});

test('shows the model that is already in use', async () => {
  model = { provider: 'claude-code', model: 'sonnet', whisperModel: 'base', apiKey: null };
  let settings!: ReactTestRenderer;
  await act(async () => { settings = create(<ClaudeSummarySettings />); });
  expect(settings.root.findByType(Select).props.value).toBe('sonnet');
});

test('says what could not be loaded, and loads it again', async () => {
  fail = 'get_claude_access';
  await act(async () => { view = create(<ClaudeSettings />); });
  expect(text()).toContain('Could not load the Claude settings');
  // The other half of the page still works
  expect(useForSummaries()).toHaveLength(1);

  fail = null;
  await act(async () => {
    view.root.findAll((node) => node.type === 'button' && node.props.children === 'Try again')[0].props.onClick();
  });
  expect(text()).not.toContain('Could not load the Claude settings');
  expect(allow().props['aria-checked']).toBe(false);
});
