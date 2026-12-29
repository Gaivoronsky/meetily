import React from 'react';
import { afterAll, afterEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
import type { ApiKeysStatus } from '../../src/lib/apiKeys';

const paths = ['@tauri-apps/api/core', '../../src/contexts/ConfigContext', '../../src/contexts/RecordingStateContext'];
const originals = await Promise.all(paths.map(async (path) => [path, { ...await import(path) }] as const));
afterAll(() => { for (const [path, exports] of originals) mock.module(path, () => exports); });

const apiKeysStatus: ApiKeysStatus = { place: 'keychain', error: null };
let key = '';
mock.module(paths[0], () => ({ ...originals[0][1], invoke: async (command: string) => (command === 'api_get_transcript_api_key' ? key : null) }));
mock.module(paths[1], () => ({ ...originals[1][1], useConfig: () => ({ selectedLanguage: 'auto', apiKeysStatus }) }));
mock.module(paths[2], () => ({ ...originals[2][1], useRecordingState: () => ({ isRecording: false }) }));
const { TranscriptSettings } = await import('../../src/components/TranscriptSettings');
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

test('the older Parakeet is not said to detect languages', async () => {
  const row = (model: string) => act(async () => { view = create(<LanguageSelection selectedLanguage="auto" provider="parakeet" model={model} />); });
  await row('parakeet-tdt-0.6b-v2-int8');
  expect(text()).toContain('This model knows no other language.');
  expect(text()).not.toContain('Automatic');
  await act(async () => { view.unmount(); });
  await row('parakeet-tdt-0.6b-v3-int8');
  expect(text()).toContain('Automatic');
});
