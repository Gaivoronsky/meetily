import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const originalCore = { ...await import('@tauri-apps/api/core') };
const originalEvent = { ...await import('@tauri-apps/api/event') };
const originalToast = { ...await import('sonner') };
afterAll(() => {
  mock.module('@tauri-apps/api/core', () => originalCore);
  mock.module('@tauri-apps/api/event', () => originalEvent);
  mock.module('sonner', () => originalToast);
});

const originalWindow = Object.getOwnPropertyDescriptor(globalThis, 'window');
let fail: string | null;
let agents: any[];
let silent: Array<{ path: string; name: string }>;
let hasDictation: boolean;
let connections: { claude_code_command: string; claude_code_names: string[]; is_claude_code_lost: boolean; is_claude_desktop_lost: boolean };
/** While the access is being saved */
let saving: Promise<void>;
/** While an agent is asked for its version */
let connecting: Promise<void>;
let model: { provider: string; model: string; whisperModel: string; apiKey: string | null };
const invoke = mock(async (command: string, args?: any): Promise<unknown> => {
  if (command === fail) throw 'Disk is full';
  if (command === 'set_claude_access') await saving;
  if (command === 'api_get_model_config') return model;
  if (command === 'get_agent_status') return structuredClone(agents);
  if (command === 'set_agent_connected') await connecting;
  if (command === 'set_agent_connected') agents = agents.map((agent) => (agent.id === args.agent ? { ...agent, connected: args.connected, outdated: false } : agent));
  if (command === 'get_silent_projects') return structuredClone(silent);
  if (command === 'end_silence_of_project') silent = silent.filter(({ path }) => path !== args.path);
  return command === 'get_claude_access'
    ? { enabled: false, dictations: false, vocabulary: false, replacements: false, has_dictation: hasDictation, ...connections } : null;
});
const emit = mock(async (_event: string, _payload?: unknown) => {});
const showError = mock((_title: string, _options?: unknown) => {});
mock.module('@tauri-apps/api/core', () => ({ ...originalCore, invoke }));
mock.module('@tauri-apps/api/event', () => ({ ...originalEvent, emit }));
mock.module('sonner', () => ({ ...originalToast, toast: { error: showError, success: () => {} } }));
const { AgentSettings } = await import('../../src/components/AgentSettings');
const { ClaudeSettings } = await import('../../src/components/ClaudeSettings');
const { ClaudeSummarySettings } = await import('../../src/components/ClaudeSummarySettings');
const { AnswerShortcut } = await import('../../src/components/Settings/AnswerShortcut');
const { DictationContext } = await import('../../src/contexts/DictationContext');
const { Select } = await import('../../src/components/ui/select');

let view: ReactTestRenderer;
const text = () => JSON.stringify(view.toJSON());
const allow = () => view.root.findByProps({ id: 'claude-access', role: 'switch' });
const click = (title: string) => act(async () => { view.root.findAll((node) => node.type === 'button' && node.props.title === title)[0].props.onClick(); });
beforeEach(async () => {
  Object.defineProperty(globalThis, 'window', { configurable: true, value: new EventTarget() });
  agents = [];
  silent = [];
  hasDictation = true;
  connections = { claude_code_command: 'claude mcp add tandem', claude_code_names: [], is_claude_code_lost: false, is_claude_desktop_lost: false };
  saving = Promise.resolve();
  connecting = Promise.resolve();
  fail = null;
  model = { provider: 'openai', model: 'gpt', whisperModel: 'base', apiKey: 'secret' };
  emit.mockClear();
  invoke.mockClear();
  showError.mockClear();
  await act(async () => { view = create(<ClaudeSettings />); });
});
afterEach(async () => {
  await act(async () => { view.unmount(); });
  if (originalWindow) Object.defineProperty(globalThis, 'window', originalWindow); else Reflect.deleteProperty(globalThis, 'window');
});

test('the switch for the meetings says that Claude gets the tasks too', () => {
  expect(view.root.findByProps({ id: 'claude-access-about' }).props.children).toContain('read all meetings and tasks on this computer, also tasks that you have written yourself');
});

test('ways to connect appear only after access is allowed', async () => {
  expect(text()).not.toContain('claude mcp add');
  await act(async () => { view.root.findByProps({ id: 'claude-access' }).props.onCheckedChange(true); });
  expect(invoke).toHaveBeenLastCalledWith('set_claude_access', { access: { enabled: true, dictations: false, vocabulary: false, replacements: false } });
  expect(text()).toContain('claude mcp add tandem');
  expect(allow().props['aria-checked']).toBe(true);
});

test('dictations and the vocabulary are allowed one by one, also without the meetings', async () => {
  const change = (id: string, isOn: boolean) => act(async () => { view.root.findByProps({ id }).props.onCheckedChange(isOn); });
  await change('claude-dictations', true);
  expect(invoke).toHaveBeenLastCalledWith('set_claude_access', { access: { enabled: false, dictations: true, vocabulary: false, replacements: false } });
  expect(text()).toContain('claude mcp add tandem');
  await change('claude-vocabulary', true);
  await change('claude-dictations', false);
  expect(invoke).toHaveBeenLastCalledWith('set_claude_access', { access: { enabled: false, dictations: false, vocabulary: true, replacements: false } });
  expect(allow().props['aria-checked']).toBe(false);
});

test('a connection to the old place of the app is told, and how to connect again', async () => {
  const comeBack = () => act(async () => { globalThis.window.dispatchEvent(new Event('focus')); });
  await act(async () => { view.root.findByProps({ id: 'claude-access' }).props.onCheckedChange(true); });
  expect(text()).toContain('Run this command once.');
  connections = { claude_code_command: 'claude mcp remove meetily', claude_code_names: ['meetily'], is_claude_code_lost: true, is_claude_desktop_lost: true };
  await comeBack();
  for (const part of ['leads to the old place of the app', 'claude mcp remove meetily', 'looks for the app at its old place']) expect(text()).toContain(part);
  // It has not read the switches again, which were off there
  expect(allow().props['aria-checked']).toBe(true);
  await act(async () => { view.root.findAll((node) => node.type === 'button' && node.props.children === 'Add to Claude')[0].props.onClick(); });
  expect(text()).not.toContain('looks for the app at its old place');
  connections = { ...connections, is_claude_code_lost: false, is_claude_desktop_lost: false };
  await comeBack();
  expect(text()).toContain('It is connected, as “meetily”');
  connections = { ...connections, claude_code_names: ['tandem', 'meetily'] };
  await comeBack();
  expect(text()).toContain('It is connected 2 times, as “tandem” and “meetily”. This command leaves the first one.');
});

test('replacements need their own switch, which goes with the vocabulary', async () => {
  const change = (id: string, isOn: boolean) => act(async () => { view.root.findByProps({ id }).props.onCheckedChange(isOn); });
  expect(view.root.findAllByProps({ id: 'claude-replacements' })).toHaveLength(0);
  await change('claude-vocabulary', true);
  const replacements = () => view.root.findByProps({ id: 'claude-replacements', role: 'switch' });
  expect(replacements().props['aria-checked']).toBe(false);
  expect(text()).toContain('goes into every program that you dictate into');
  await change('claude-replacements', true);
  expect(invoke).toHaveBeenLastCalledWith('set_claude_access', { access: { enabled: false, dictations: false, vocabulary: true, replacements: true } });
  // It does not come back by itself with the vocabulary
  await change('claude-vocabulary', false);
  expect(invoke).toHaveBeenLastCalledWith('set_claude_access', { access: { enabled: false, dictations: false, vocabulary: false, replacements: false } });
  await change('claude-vocabulary', true);
  expect(replacements().props['aria-checked']).toBe(false);
});

test('a switch is not turned back by the next one while it is being saved', async () => {
  let finish = () => {};
  saving = new Promise((resolve) => { finish = resolve; });
  const change = (id: string, isOn: boolean) => act(async () => { view.root.findByProps({ id }).props.onCheckedChange(isOn); });
  await change('claude-dictations', true);
  await change('claude-dictations', false);
  await change('claude-vocabulary', true);
  expect(invoke).toHaveBeenLastCalledWith('set_claude_access', { access: { enabled: false, dictations: false, vocabulary: true, replacements: false } });
  await change('claude-access', true);
  expect(invoke).toHaveBeenLastCalledWith('set_claude_access', { access: { enabled: true, dictations: false, vocabulary: true, replacements: false } });
  await act(async () => { finish(); });
  expect(allow().props['aria-checked']).toBe(true);
});

test('without dictation there is nothing to allow for it', async () => {
  hasDictation = false;
  await act(async () => { view = create(<ClaudeSettings />); });
  expect(view.root.findAllByProps({ id: 'claude-dictations' })).toHaveLength(0);
  expect(allow()).toBeDefined();
});

const showAgents = () => act(async () => { view = create(<AgentSettings />); });
const claudeCode = { id: 'claude-code', name: 'Claude Code', found: true, connected: true, outdated: true, file: '~/.claude/settings.json', problem: null };

test('hooks that are new can be added', async () => {
  agents = [{ ...claudeCode, outdated: false }];
  await showAgents();
  expect(text()).not.toContain('are missing');
  agents = [claudeCode];
  await act(async () => { globalThis.window.dispatchEvent(new Event('focus')); });
  expect(text()).toContain('Some hooks of Claude Code are missing');
  await act(async () => {
    view.root.findAll((node) => node.type === 'button' && node.props.children === 'Add them')[0].props.onClick();
  });
  expect(invoke).toHaveBeenCalledWith('set_agent_connected', { agent: 'claude-code', connected: true });
  expect(text()).not.toContain('are missing');
});

test('every agent that is there says what it can do and what an older version lacks', async () => {
  const agent = (id: string, more = {}) => ({ id, name: `Agent ${id}`, found: true, connected: true, outdated: false, file: `~/.${id}`, problem: null, ...more });
  agents = [claudeCode, agent('codex', { outdated: true }), agent('cursor', { outdated: true }), agent('grok', { outdated: true }), agent('opencode', { outdated: true }), agent('pi', { found: false, connected: false }), agent('deepseek', { outdated: true })];
  await showAgents();
  for (const id of ['codex', 'cursor', 'grok', 'opencode', 'deepseek']) expect(view.root.findByProps({ id: `agent-${id}`, role: 'switch' }).props['aria-checked']).toBe(true);
  expect(view.root.findAllByProps({ id: 'agent-pi' })).toHaveLength(0);
  expect(text()).toContain('the card only says so');
  expect(text()).toContain('you cannot answer its questions here');
  expect(text()).toContain('does not show its last message');
  expect(text()).toContain('a permission can only be given once here');
  expect(text()).toContain('you answer in its own page. It is a preview');
  expect(text()).toContain('Start DeepSeek Harness again after that');
  expect(text()).toContain('They are from another version of Tandem.');
});

test('a project that became silent on the card can show its cards again', async () => {
  agents = [{ ...claudeCode, outdated: false }];
  silent = [{ path: '/home/me/work', name: '~/work' }];
  await showAgents();
  expect(text()).toContain('No cards from:');
  await click('Show the cards of /home/me/work again');
  expect(silent).toEqual([]);
  expect(text()).not.toContain('No cards from:');
});

const changeSettings = mock((_choice: object) => {});
const dictation = { overview: { supported: true, modes: { modes: [] }, settings: { answer: 'alt+KeyA' } }, changeSettings } as any;
const showAnswer = () => act(async () => { view = create(<DictationContext.Provider value={dictation}><AnswerShortcut /></DictationContext.Provider>); });

test('the keys for an answer are offered only with a connected agent', async () => {
  // This one takes no answer
  agents = [{ ...claudeCode, connected: false }, { ...claudeCode, id: 'deepseek' }];
  await showAnswer();
  expect(view.toJSON()).toBeNull();
  agents = [claudeCode];
  await act(async () => { globalThis.window.dispatchEvent(new Event('focus')); });
  await click('Remove the shortcut');
  expect(changeSettings.mock.calls).toEqual([[{ answer: null }]]);
  fail = 'get_agent_status';
  await showAnswer();
  expect(text()).toContain('Disk is full');
});

test('the keys for an answer wait for an agent that is still being connected', async () => {
  agents = [{ ...claudeCode, connected: false }];
  let finish = () => {};
  connecting = new Promise((resolve) => { finish = resolve; });
  await showAgents();
  await act(async () => { view.root.findByProps({ id: 'agent-claude-code' }).props.onCheckedChange(true); });
  // Another section opens meanwhile
  await act(async () => { view.unmount(); });
  await showAnswer();
  await act(async () => { finish(); });
  expect(text()).toContain('Speak an answer');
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
