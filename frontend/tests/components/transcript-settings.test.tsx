import React from 'react';
import { afterAll, afterEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
import type { ApiKeysStatus } from '../../src/lib/apiKeys';

const paths = ['@tauri-apps/api/core', '../../src/contexts/ConfigContext', '../../src/contexts/RecordingStateContext', '@tauri-apps/api/event'];
const originals = await Promise.all(paths.map(async (path) => [path, { ...await import(path) }] as const));
afterAll(() => { for (const [path, exports] of originals) mock.module(path, () => exports); });

const apiKeysStatus: ApiKeysStatus = { place: 'keychain', error: null };
let key = '';
mock.module(paths[0], () => ({ ...originals[0][1], invoke: async (command: string) => (command === 'api_get_transcript_api_key' ? key : command === 'cohere_get_available_models' ? [] : null) }));
mock.module(paths[1], () => ({ ...originals[1][1], useConfig: () => ({ selectedLanguage: 'auto', apiKeysStatus }) }));
mock.module(paths[2], () => ({ ...originals[2][1], useRecordingState: () => ({ isRecording: false }) }));
mock.module(paths[3], () => ({ ...originals[3][1], listen: async () => () => {} }));
const { TranscriptSettings } = await import('../../src/components/TranscriptSettings');
const { CohereModelManager } = await import('../../src/components/CohereModelManager');
const { SearchSelect } = await import('../../src/components/SearchSelect');
const { LanguageSelection } = await import('../../src/components/LanguageSelection');

let view: ReactTestRenderer;
const show = () => act(async () => {
  view = create(<TranscriptSettings transcriptModelConfig={{ provider: 'groq', model: 'llama-3.3-70b-versatile' }} setTranscriptModelConfig={() => {}} />);
});
const text = () => JSON.stringify(view.toJSON());
afterEach(async () => { await act(async () => { view.unmount(); }); });

/** Only a configuration of an earlier version can have a company here */
test('it says where the key of a company is, if there is one', async () => {
  await show();
  expect(text()).toContain('API key');
  expect(text()).not.toContain('keychain');
  await act(async () => { view.unmount(); });
  key = 'made-up';
  await show();
  expect(text()).toContain('Kept in the macOS keychain');
});

test('Cohere can be told one of its languages, and says which one it does not know', async () => {
  await act(async () => { view = create(<LanguageSelection selectedLanguage="ru" provider="cohere" model="transcribe-2-nano" />); });
  const { value, options } = view.root.findByType(SearchSelect).props;
  expect(value).toBe('auto');
  expect(options).toHaveLength(15);
  expect(options.map(({ value }: { value: string }) => value)).not.toContain('ru');
  expect(text()).toContain('This model knows only the 14 languages of the list, not Russian.');
});

test('Cohere has its list of models, and says there which languages it knows', async () => {
  const choose = mock((_config: object) => {});
  await act(async () => {
    view = create(<TranscriptSettings transcriptModelConfig={{ provider: 'cohere', model: 'transcribe-2-nano' }} setTranscriptModelConfig={choose} />);
  });
  expect(text()).toContain('14 languages, not Russian. You can set the language.');
  const { selectedModel, onModelSelect } = view.root.findByType(CohereModelManager).props;
  expect(selectedModel).toBe('transcribe-2-nano');
  await act(async () => { onModelSelect('transcribe-2'); });
  expect(choose).toHaveBeenCalledWith({ provider: 'cohere', model: 'transcribe-2' });
});

test('the older Parakeet is not said to detect languages', async () => {
  const row = (model: string) => act(async () => { view = create(<LanguageSelection selectedLanguage="auto" provider="parakeet" model={model} />); });
  await row('parakeet-tdt-0.6b-v2-int8');
  expect(text()).toContain('This model knows no other language.');
  expect(text()).not.toContain('Automatic');
  await act(async () => { view.unmount(); });
  await row('parakeet-tdt-0.6b-v3-int8');
  expect(text()).toContain('Automatic');
});
