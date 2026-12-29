import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
import type { ModelConfig } from '../../src/components/ModelSettingsModal';
import type { ApiKeysStatus } from '../../src/lib/apiKeys';

const paths = [
  '@tauri-apps/api/core', '@tauri-apps/api/event', '../../src/contexts/ConfigContext', '../../src/contexts/OllamaDownloadContext',
  '../../src/components/ui/select', '../../src/components/SearchSelect',
];
const originals = await Promise.all(paths.map(async (path) => [path, { ...await import(path) }] as const));
afterAll(() => { for (const [path, exports] of originals) mock.module(path, () => exports); });

let saved: ModelConfig;
let modelsError: unknown = null;
const providerApiKeys: Record<string, string | null> = { groq: 'key' };
let customServer: Record<string, unknown> | null = null;
let isServerRefused = false;
const builtinModels = ['gemma3:1b', 'qwen3.5:4b'].map((name, index) => ({
  name, display_name: name, status: { type: 'available' }, size_mb: 1000 * (index + 1), context_size: 32768, description: '',
}));
const IN_KEYCHAIN: ApiKeysStatus = { place: 'keychain', error: null };
let apiKeysStatus: ApiKeysStatus | null = IN_KEYCHAIN;
const askForApiKeys = mock(async () => {});
const setModelConfig = mock((_config: ModelConfig) => {});
const invoke = mock(async (command: string): Promise<unknown> => {
  if (command === 'get_ollama_models' && modelsError) throw modelsError;
  if (command === 'builtin_ai_list_models') return builtinModels;
  if (command === 'api_get_custom_openai_config' && isServerRefused) throw 'Not allowed.';
  if (command === 'api_get_custom_openai_config') return customServer;
  if (command === 'get_claude_code_status') return { installed: true, signed_in: true, version: '2.1.358' };
  return [];
});
const Pass = ({ children }: { children?: React.ReactNode }) => <>{children}</>;
mock.module('@tauri-apps/api/core', () => ({ invoke }));
mock.module('@tauri-apps/api/event', () => ({ listen: async () => () => {} }));
mock.module('../../src/contexts/ConfigContext', () => ({
  useConfig: () => ({ modelConfig: saved, setModelConfig, providerApiKeys, apiKeysStatus, askForApiKeys }),
}));
const noDownloads = new Set<string>();
mock.module('../../src/contexts/OllamaDownloadContext', () => ({
  useOllamaDownload: () => ({ isDownloading: () => false, getProgress: () => undefined, downloadingModels: noDownloads }),
}));
mock.module('../../src/components/ui/select', () => ({
  Select: ({ onValueChange, children }: { onValueChange: (value: string) => void; children?: React.ReactNode }) =>
    <select onChange={(event) => onValueChange(event as unknown as string)}>{children}</select>,
  SelectContent: Pass, SelectItem: Pass, SelectTrigger: Pass, SelectValue: Pass,
}));
mock.module('../../src/components/SearchSelect', () => ({ SearchSelect: ({ value }: { value: string }) => <i>{value}</i> }));
const { ModelSettingsModal } = await import('../../src/components/ModelSettingsModal');

const onSave = mock((_config: ModelConfig) => {});
let view: ReactTestRenderer;
const draw = () => <ModelSettingsModal modelConfig={saved} setModelConfig={() => {}} onSave={onSave} skipInitialFetch />;
async function show() {
  await act(async () => { view = create(draw()); });
}
const choose = (provider: string) => act(async () => { view.root.findByType('select').props.onChange(provider); });
const typeKey = (key: string) =>
  act(async () => { view.root.findAllByType('input')[0].props.onChange({ target: { value: key } }); });
const saveButton = () => view.root.findAllByType('button').find((button) => button.props.children === 'Save')!;
const screen = () => JSON.stringify(view.toJSON());

beforeEach(() => {
  const storage = new Map<string, string>();
  Object.defineProperty(globalThis, 'localStorage', {
    configurable: true,
    value: { getItem: (key: string) => storage.get(key) ?? null, setItem: (key: string, value: string) => storage.set(key, value) },
  });
  saved = { provider: 'claude-code', model: 'opus', whisperModel: 'large-v3' };
  modelsError = null;
  apiKeysStatus = IN_KEYCHAIN;
  customServer = null;
  isServerRefused = false;
  askForApiKeys.mockClear();
  setModelConfig.mockClear();
  invoke.mockClear();
  onSave.mockClear();
});
afterEach(async () => {
  await act(async () => view.unmount());
  Reflect.deleteProperty(globalThis, 'localStorage');
});

test('a provider that was only looked at does not get the next transcript', async () => {
  await show();
  await choose('groq');
  expect(setModelConfig).not.toHaveBeenCalled();
  expect(screen()).toContain('Claude Opus is used until you save');

  await act(async () => saveButton().props.onClick());
  expect(onSave.mock.calls[0][0]).toMatchObject({ provider: 'groq', apiKey: 'key' });
  // The parent applies it when the backend has saved it. Until then, or if that fails, nothing changes.
  expect(setModelConfig).not.toHaveBeenCalled();
  expect(screen()).toContain('Claude Opus is used until you save');
});

test('asks for the models of a key once, and never with the key of another provider', async () => {
  saved = { provider: 'groq', model: 'llama-3.3-70b-versatile', whisperModel: 'large-v3' };
  await show();
  await choose('openai');
  for (const key of ['s', 'sk', 'sk-1']) await typeKey(key);
  await act(async () => { await new Promise((resolve) => setTimeout(resolve, 450)); });
  const requests = invoke.mock.calls.filter(([command]) => /^get_(openai|groq|anthropic)_models$/.test(command));
  expect(requests).toEqual([['get_openai_models', { apiKey: 'sk-1' }]] as never);
});

test('Gemini and Grok have keys and models of their own', async () => {
  await show();
  await choose('gemini');
  expect(screen()).toContain('With a free key, Google may use the texts');
  expect(screen()).toContain('gemini-3.8-flash');
  expect(saveButton().props.disabled).toBe(true);
  await typeKey('made-up');
  await act(async () => { await new Promise((resolve) => setTimeout(resolve, 450)); });
  expect(invoke.mock.calls.filter(([command]) => command === 'get_gemini_models')).toEqual([['get_gemini_models', { apiKey: 'made-up' }]] as never);
  await act(async () => saveButton().props.onClick());
  expect(onSave.mock.calls[0][0]).toMatchObject({ provider: 'gemini', model: 'gemini-3.8-flash', apiKey: 'made-up' });
  // The key does not go to the other company
  await choose('grok');
  expect(screen()).toContain('Enter the API key first');
});

test('says that an edited key is not saved yet', async () => {
  saved = { provider: 'groq', model: 'llama-3.3-70b-versatile', whisperModel: 'large-v3' };
  await show();
  expect(screen()).not.toContain('not saved yet');
  await typeKey('another key');
  expect(screen()).toContain('The changes are not saved yet');
});

test('says what is missing before it can be saved', async () => {
  await show();
  await choose('openai');
  expect(saveButton().props.disabled).toBe(true);
  expect(screen()).toContain('Enter the API key first');
});

test('says where the key is', async () => {
  saved = { provider: 'groq', model: 'llama-3.3-70b-versatile', whisperModel: 'large-v3' };
  await show();
  expect(screen()).toContain('Kept in the macOS keychain');
  await act(async () => view.unmount());
  apiKeysStatus = { place: 'database', error: null };
  await show();
  expect(screen()).toContain('Kept in the database of Meetily as plain text');
});

test('an empty field does not say that a key is kept', async () => {
  await show();
  for (const provider of ['openai', 'custom-openai']) {
    await choose(provider);
    expect(screen()).toContain('Will be kept in the macOS keychain');
    expect(screen()).not.toContain('Kept in');
  }
  customServer = { endpoint: 'http://localhost:1/v1', model: 'small', apiKey: 'made-up' };
  await choose('groq');
  await choose('custom-openai');
  expect(screen()).toContain('Kept in the macOS keychain');

  // Old keys that could not be moved are still in the database. A new one does not go there
  apiKeysStatus = { place: 'database', error: 'Not allowed.' };
  customServer = { endpoint: 'http://localhost:1/v1', model: 'small', apiKey: null };
  await choose('groq');
  expect(screen()).toContain('Kept in the database of Meetily as plain text');
  await choose('custom-openai');
  expect(screen()).toContain('Will be kept in the macOS keychain');
});

test('a key that is not known does not look like none', async () => {
  apiKeysStatus = { place: 'keychain', error: 'Choose Try again and Always Allow.' };
  isServerRefused = true;
  await show();
  for (const provider of ['openai', 'custom-openai']) {
    await choose(provider);
    expect(view.root.findAllByType('input')).toHaveLength(0);
    expect(screen()).toContain('The API keys could not be read');
    expect(screen()).toContain('Choose Try again and Always Allow.');
    expect(screen()).not.toContain('Enter the API key first');
    expect(saveButton().props.disabled).toBe(true);
  }
  // One that is known is shown and can be used
  await choose('groq');
  expect(view.root.findAllByType('input')[0].props.value).toBe('key');
  expect(saveButton().props.disabled).toBe(false);
  await act(async () => view.root.findAllByType('button').find(({ props }) => props.children === 'Try again')!.props.onClick());
  expect(askForApiKeys).toHaveBeenCalledTimes(1);
});

test('a custom server that could not be moved can be used', async () => {
  apiKeysStatus = { place: 'database', error: 'Not allowed.' };
  customServer = { endpoint: 'http://localhost:1/v1', model: 'small', apiKey: 'made-up' };
  await show();
  await choose('custom-openai');
  expect(screen()).toContain('The API keys could not be moved to the keychain');
  expect(view.root.findAllByType('input').map(({ props }) => props.value)).toEqual(['http://localhost:1/v1', 'small', 'made-up']);
  expect(saveButton().props.disabled).toBe(false);
});

test('the custom server comes back when macOS has answered', async () => {
  apiKeysStatus = null;
  isServerRefused = true;
  await show();
  await choose('custom-openai');
  expect(screen()).toContain('Waiting for the macOS keychain');
  expect(view.root.findAllByType('input')).toHaveLength(0);

  apiKeysStatus = IN_KEYCHAIN;
  isServerRefused = false;
  customServer = { endpoint: 'http://localhost:1/v1', model: 'small', apiKey: 'made-up' };
  await act(async () => { view.update(draw()); });
  expect(view.root.findAllByType('input').map(({ props }) => props.value)).toEqual(['http://localhost:1/v1', 'small', 'made-up']);
});

test('a provider without a key does not get that of another one', async () => {
  saved = { provider: 'groq', model: 'llama-3.3-70b-versatile', whisperModel: 'large-v3' };
  await show();
  await choose('claude-code');
  await act(async () => saveButton().props.onClick());
  expect(onSave.mock.calls[0][0]).toMatchObject({ provider: 'claude-code', apiKey: null });
});

test('returns to the built-in model that was used last, not to the first one', async () => {
  localStorage.setItem('providerModelMap', JSON.stringify({ 'builtin-ai': 'qwen3.5:4b' }));
  await show();
  await choose('builtin-ai');
  await act(async () => saveButton().props.onClick());
  expect(onSave.mock.calls[0][0]).toMatchObject({ provider: 'builtin-ai', model: 'qwen3.5:4b' });
});

test('recognizes that Ollama is not running, though Tauri fails with a string', async () => {
  saved = { provider: 'ollama', model: '', whisperModel: 'large-v3' };
  modelsError = 'Cannot connect to Ollama server. Please check if the server is running.';
  await show();
  expect(screen()).toContain('Download Ollama');
});
