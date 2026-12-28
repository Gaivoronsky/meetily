import React from 'react';
import { afterAll, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const originalCore = { ...await import('@tauri-apps/api/core') };
const originalEvent = { ...await import('@tauri-apps/api/event') };
const originalOnboarding = { ...await import('../../src/contexts/OnboardingContext') };
afterAll(() => {
  mock.module('@tauri-apps/api/core', () => originalCore);
  mock.module('@tauri-apps/api/event', () => originalEvent);
  mock.module('../../src/contexts/OnboardingContext', () => originalOnboarding);
});

let installed: boolean;
const goNext = mock(() => {});
const invoke = mock(async (command: string, _args?: unknown): Promise<unknown> => {
  if (command === 'get_claude_code_status') return { installed, signed_in: true, version: '2.1.358' };
  if (command === 'api_get_model_config') return { provider: 'builtin-ai', model: 'qwen', whisperModel: 'large-v3' };
  return null;
});
mock.module('@tauri-apps/api/core', () => ({ ...originalCore, invoke }));
mock.module('@tauri-apps/api/event', () => ({ ...originalEvent, emit: async () => {} }));
mock.module('../../src/contexts/OnboardingContext', () => ({
  ...originalOnboarding, useOnboarding: () => ({ goNext, goPrevious: () => {}, databaseExists: true }),
}));
const { SetupOverviewStep } = await import('../../src/components/onboarding/steps/SetupOverviewStep');

const saved = () => invoke.mock.calls.filter(([command]) => command === 'api_save_model_config');
const button = (view: ReactTestRenderer, label: string) =>
  view.root.findAll((node) => node.type === 'button' && node.props.children === label);
async function show(hasClaudeCode: boolean | null = installed): Promise<ReactTestRenderer> {
  let view!: ReactTestRenderer;
  await act(async () => { view = create(<SetupOverviewStep hasClaudeCode={hasClaudeCode} />); });
  return view;
}
beforeEach(() => { invoke.mockClear(); goNext.mockClear(); });

test('Claude is offered with a notice, and stays off without consent', async () => {
  installed = true;
  const view = await show();
  const screen = JSON.stringify(view.toJSON());
  expect(screen).toContain('Transcripts are sent to Anthropic');
  // The offer appears late and must not push the main button from under the pointer
  expect(screen.indexOf("Let's go")).toBeLessThan(screen.indexOf('Use for summaries'));
  await act(async () => { button(view, "Let's go")[0].props.onClick(); });
  expect(goNext).toHaveBeenCalledTimes(1);
  expect(saved()).toHaveLength(0);
});

test('consent makes Claude the summary model', async () => {
  installed = true;
  const view = await show();
  await act(async () => { button(view, 'Use for summaries')[0].props.onClick(); });
  expect(saved()[0][1]).toMatchObject({ provider: 'claude-code', model: 'opus' });
});

test('Claude is not mentioned if Claude Code is not installed', async () => {
  installed = false;
  expect(JSON.stringify((await show()).toJSON())).not.toContain('Claude');
});

test('the place under the button stays the same after the answer about Claude Code', async () => {
  const places = (view: ReactTestRenderer) =>
    view.root.findAll((node) => node.type === 'div' && String(node.props.className).includes('flex-1 overflow-y-auto')).length;
  const view = await show(null);
  expect(places(view)).toBe(1);
  await act(async () => { view.update(<SetupOverviewStep hasClaudeCode={false} />); });
  expect(places(view)).toBe(1);
  expect(places(await show(false))).toBe(0);
});
