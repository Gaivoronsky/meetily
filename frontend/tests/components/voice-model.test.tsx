import React from 'react';
import { afterAll, afterEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const core = { ...await import('@tauri-apps/api/core') };
const context = { ...await import('../../src/contexts/ConfigContext') };
afterAll(() => {
  mock.module('@tauri-apps/api/core', () => core);
  mock.module('../../src/contexts/ConfigContext', () => context);
});

const downloaded = { status: 'Available', size_mb: 1 };
const answers: Record<string, unknown> = {
  get_voice_models: { models: [{ id: 'deepgram/nova-3', company: 'Deepgram', name: 'Nova-3' }], with_key: [], keys: { place: 'keychain', error: null } },
  whisper_get_available_models: [{ name: 'small', ...downloaded }, { name: 'large-v3', size_mb: 1, status: 'Missing' }],
  parakeet_get_available_models: [{ name: 'parakeet-tdt-0.6b-v3-int8', ...downloaded }],
  tinyasr_get_available_models: [{ name: 'en-ru-uk', title: 'English, Russian, Ukrainian', languages: ['en'], ...downloaded }],
  cohere_get_available_models: [{ name: 'transcribe-2-nano', title: 'Cohere Transcribe 2 Nano', languages: ['en'], ...downloaded }, { name: 'transcribe-2', size_mb: 1, status: 'Missing' }],
};
mock.module('@tauri-apps/api/core', () => ({ ...core, invoke: async (command: string) => answers[command] }));
const askForApiKeys = mock(async () => {});
const refreshApiKeys = mock(async () => {});
mock.module('../../src/contexts/ConfigContext', () => ({ ...context, useConfig: () => ({ askForApiKeys, refreshApiKeys }) }));
const { VoiceModelRows } = await import('../../src/components/Dictation/VoiceModel');
const { DictationContext } = await import('../../src/contexts/DictationContext');
const { Select, SelectContent, SelectItem } = await import('../../src/components/ui/select');

let view: ReactTestRenderer;
let chosen: string | null | undefined;
const show = (value: string | null) => act(async () => { view = create(<VoiceModelRows value={value} onChange={(model) => { chosen = model; }} />); });
afterEach(async () => {
  await act(async () => { view.unmount(); });
  chosen = undefined;
});

/** The closed list is not drawn, so its choices are read from what it was given */
function choices(node: React.ReactNode): string[] {
  return React.Children.toArray(node).flatMap((child) => {
    if (!React.isValidElement<{ value?: string; children?: React.ReactNode }>(child)) return [];
    return child.type === SelectItem ? [child.props.value!] : choices(child.props.children);
  });
}
const names = (node: React.ReactNode): string[] => React.Children.toArray(node).flatMap((child) => {
  if (!React.isValidElement<{ children?: React.ReactNode }>(child)) return [];
  return child.type === SelectItem ? [React.Children.toArray(child.props.children).join('')] : names(child.props.children);
});
const offered = () => choices(view.root.findByType(SelectContent).props.children);
const text = () => JSON.stringify(view.toJSON());

test('the downloaded models of this Mac are offered besides the companies', async () => {
  await show(null);
  expect(offered()).toEqual(['local', 'localWhisper/small', 'parakeet/parakeet-tdt-0.6b-v3-int8', 'tinyasr/en-ru-uk', 'cohere/transcribe-2-nano', 'deepgram/nova-3']);
  expect(text()).toContain('The one of Settings > Transcription. The sound stays on this Mac.');
  await act(async () => { view.root.findByType(Select).props.onValueChange('localWhisper/small'); });
  expect(chosen).toBe('localWhisper/small');
  await act(async () => { view.root.findByType(Select).props.onValueChange('local'); });
  expect(chosen).toBeNull();
});

test('models with a star come first, in the order of the stars, and only once', async () => {
  const starred_models = ['deepgram/nova-3', 'localWhisper/large-v3', 'tinyasr/en-ru-uk'];
  await act(async () => {
    view = create(<DictationContext.Provider value={{ overview: { settings: { starred_models } } } as any}><VoiceModelRows value={null} onChange={() => {}} /></DictationContext.Provider>);
  });
  // One that is not downloaded is not offered, whatever its star says
  expect(offered()).toEqual(['local', 'deepgram/nova-3', 'tinyasr/en-ru-uk', 'localWhisper/small', 'parakeet/parakeet-tdt-0.6b-v3-int8', 'cohere/transcribe-2-nano']);
});

test('a model of Cohere says in the list that it does not know every language', async () => {
  await show(null);
  expect(names(view.root.findByType(SelectContent).props.children)).toContain('Cohere Transcribe 2 Nano (14 languages, not Russian)');
});

test('an own model on this Mac needs no key, and says when it is gone', async () => {
  await show('localWhisper/small');
  expect(text()).toContain('Only for this mode. The sound stays on this Mac.');
  expect(text()).not.toContain('Key for');
  await act(async () => { view.unmount(); });
  await show('localWhisper/large-v3');
  expect(text()).toContain('It is not downloaded, so the model of Settings > Transcription writes the text.');
  expect(offered()).toContain('localWhisper/large-v3');
  await act(async () => { view.unmount(); });
  await show('deepgram/nova-3');
  expect(text()).toContain('Key for Deepgram');
});

test('it says where a key is, and why one is not known', async () => {
  const models = answers.get_voice_models as Record<string, unknown>;
  answers.get_voice_models = { ...models, with_key: ['deepgram'] };
  await show('deepgram/nova-3');
  expect(text()).toContain('Kept in the macOS keychain.');
  await act(async () => { view.unmount(); });

  answers.get_voice_models = { ...models, keys: { place: 'keychain', error: 'Not allowed.' } };
  await show('deepgram/nova-3');
  expect(text()).toContain('The API keys could not be read');
  expect(text()).toContain('Not allowed.');
  // Not an empty field
  expect(text()).not.toContain('Key for Deepgram');
  answers.get_voice_models = { ...models, with_key: ['deepgram'] };
  await act(async () => { view.root.findAllByType('button').find(({ props }) => props.children === 'Try again')!.props.onClick(); });
  // The language model below and Settings > Summary know it then too
  expect(askForApiKeys).toHaveBeenCalledTimes(1);
  expect(text()).toContain('Key for Deepgram');
  expect(refreshApiKeys).not.toHaveBeenCalled();
  await act(async () => { view.root.findAllByType('button').find(({ props }) => props.children === 'Remove')!.props.onClick(); });
  expect(refreshApiKeys).toHaveBeenCalledTimes(1);
  answers.get_voice_models = models;
});
