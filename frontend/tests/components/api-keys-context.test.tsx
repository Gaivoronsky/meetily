import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, spyOn, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
import type { ApiKeysStatus } from '../../src/lib/apiKeys';

const paths = ['@tauri-apps/api/core', '@tauri-apps/api/event'];
const originals = await Promise.all(paths.map(async (path) => [path, { ...await import(path) }] as const));
afterAll(() => { for (const [path, exports] of originals) mock.module(path, () => exports); });

const REFUSED: ApiKeysStatus = { place: 'keychain', error: 'Not allowed.' };
const KNOWN: ApiKeysStatus = { place: 'keychain', error: null };
/** Whoever needs a key waits for the answer to it */
let question = Promise.withResolvers<ApiKeysStatus>();
let isAllowed = false;
let provider = 'custom-openai';
const asked: unknown[] = [];
const listeners = new Map<string, (event: { payload: unknown }) => void>();
const invoke = async (command: string, args?: Record<string, unknown>): Promise<unknown> => {
  switch (command) {
    case 'check_api_keys': {
      asked.push(args);
      const status = await question.promise;
      isAllowed = !status.error;
      return status;
    }
    case 'api_get_api_key':
      if (!isAllowed) throw 'Not allowed.';
      return ['groq', 'gemini', 'grok'].includes(args!.provider as string) ? `made-up-${args!.provider}` : '';
    case 'api_get_custom_openai_config':
      if ((await question.promise).error) throw 'Not allowed.';
      return { endpoint: 'http://localhost:1/v1', model: 'small', apiKey: 'made-up-custom' };
    case 'api_get_model_config': return { provider, model: 'small', whisperModel: 'large-v3', apiKey: null };
    case 'api_get_transcript_config': return { provider: 'parakeet', model: 'small', apiKey: null };
    case 'get_ollama_models': return [];
    default: return null;
  }
};
mock.module('@tauri-apps/api/core', () => ({ ...originals[0][1], invoke }));
mock.module('@tauri-apps/api/event', () => ({
  ...originals[1][1], listen: async (name: string, listener: (event: { payload: unknown }) => void) => { listeners.set(name, listener); return () => {}; },
}));
// Other tests replace it for themselves
const { ConfigProvider, useConfig } = await import('../../src/contexts/ConfigContext');

const originalStorage = Object.getOwnPropertyDescriptor(globalThis, 'localStorage');
let view: ReactTestRenderer;
let config: ReturnType<typeof useConfig>;
const Reader = () => { config = useConfig(); return null; };
const say = (status: ApiKeysStatus) => act(async () => { question.resolve(status); });
beforeEach(async () => {
  const storage = new Map<string, string>();
  Object.defineProperty(globalThis, 'localStorage', {
    configurable: true,
    value: { getItem: (key: string) => storage.get(key) ?? null, setItem: (key: string, value: string) => storage.set(key, value) },
  });
  asked.length = 0;
  question = Promise.withResolvers();
  isAllowed = false;
  provider = 'custom-openai';
});
afterEach(async () => {
  await act(async () => { view.unmount(); });
  if (originalStorage) Object.defineProperty(globalThis, 'localStorage', originalStorage);
  else Reflect.deleteProperty(globalThis, 'localStorage');
});
const show = () => act(async () => { view = create(<ConfigProvider><Reader /></ConfigProvider>); });

test('keys that macOS refuses are not known, until the user lets it ask again', async () => {
  await show();
  expect(config.apiKeysStatus).toBeNull();
  // The model does not wait for the keys: until then it must not look like Ollama on this computer
  expect(config.isModelConfigSaved).toBe(true);
  expect(config.modelConfig).toMatchObject({ provider: 'custom-openai', model: 'small' });
  await say(REFUSED);
  expect(config.apiKeysStatus).toEqual(REFUSED);
  expect(config.providerApiKeys.groq).toBeNull();
  expect(config.modelConfig.customOpenAIEndpoint).toBeUndefined();

  question = Promise.withResolvers();
  let asking!: Promise<void>;
  await act(async () => { asking = config.askForApiKeys(); });
  expect(config.apiKeysStatus).toBeNull();
  await say(KNOWN);
  await act(async () => { await asking; });
  expect(asked).toEqual([{ again: false }, { again: true }]);
  expect(config.apiKeysStatus).toEqual(KNOWN);
  expect(config.providerApiKeys).toMatchObject({ groq: 'made-up-groq', gemini: 'made-up-gemini', grok: 'made-up-grok', openai: '' });
  expect(config.modelConfig).toMatchObject({ customOpenAIEndpoint: 'http://localhost:1/v1', customOpenAIApiKey: 'made-up-custom' });
});

test('nothing more is written or sent by itself than before, until that is switched on', async () => {
  const originalWindow = Object.getOwnPropertyDescriptor(globalThis, 'window');
  // Without a window nothing is read from the storage
  Object.defineProperty(globalThis, 'window', { configurable: true, value: new EventTarget() });
  try {
    await show();
    await say(KNOWN);
    expect([config.isAutoSummary, config.rewritesContinued, config.identifySpeakersAfterRecording]).toEqual([false, false, false]);
    await act(async () => { config.setRewritesContinued(true); });
    expect(config.rewritesContinued).toBe(true);
    await act(async () => { view.unmount(); });
    await show();
    expect([config.isAutoSummary, config.rewritesContinued]).toEqual([false, true]);
  } finally {
    if (originalWindow) Object.defineProperty(globalThis, 'window', originalWindow); else Reflect.deleteProperty(globalThis, 'window');
  }
});

test('a late answer does not undo what the user has saved meanwhile', async () => {
  await show();
  await act(async () => { listeners.get('model-config-updated')!({ payload: { provider: 'ollama', model: 'gemma3:1b', whisperModel: '' } }); });
  await say(KNOWN);
  expect(config.modelConfig).toMatchObject({ provider: 'ollama', model: 'gemma3:1b' });
  expect(config.modelConfig.customOpenAIEndpoint).toBeUndefined();
});

test('no key is written to the console', async () => {
  const written: unknown[] = [];
  const log = spyOn(console, 'log').mockImplementation((...what) => { written.push(...what); });
  try {
    provider = 'groq';
    await show();
    await say(KNOWN);
    question = Promise.withResolvers();
    await act(async () => { listeners.get('model-config-updated')!({ payload: { provider: 'groq', model: 'llama', whisperModel: '', apiKey: 'made-up-new' } }); });
    expect(config.providerApiKeys.groq).toBe('made-up-new');
    await say(KNOWN);
  } finally {
    log.mockRestore();
  }
  expect(written.length).toBeGreaterThan(0);
  expect(JSON.stringify(written)).not.toContain('made-up');
});
