import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
import { COHERE_LANGUAGES } from '../../src/lib/cohere';

const paths = [
  '@tauri-apps/api/core', '@tauri-apps/api/event', '../../src/contexts/ConfigContext', '../../src/contexts/SettingsContext', '../../src/components/ui/tabs',
  '../../src/components/ConfirmationModel/confirmation-modal', '../../src/components/Dictation/languageModel', 'next/navigation', 'sonner',
];
const originals = await Promise.all(paths.map(async (path) => ({ ...await import(path) })));
const originalStorage = Object.getOwnPropertyDescriptor(globalThis, 'localStorage');
afterAll(() => { paths.forEach((path, index) => mock.module(path, () => originals[index])); });

const model = (name: string, status: unknown = 'Available') => ({ name, size_mb: 1, status, description: '' });
const builtin = (name: string) => ({ name, display_name: name, status: { type: 'available' }, size_mb: 1000, context_size: 32768, description: '', gguf_file: '' });
const answers: Record<string, unknown> = {
  whisper_get_available_models: [model('small'), model('large-v3', 'Missing')],
  parakeet_get_available_models: [model('parakeet-tdt-0.6b-v3-int8'), model('parakeet-tdt-0.6b-v2-int8')],
  tinyasr_get_available_models: [{ ...model('en-ru-uk'), title: 'English, Russian, Ukrainian', languages: ['en', 'ru', 'uk'] }],
  cohere_get_available_models: [
    { ...model('transcribe-2-nano'), title: 'Cohere Transcribe 2 Nano', languages: COHERE_LANGUAGES },
    { ...model('transcribe-2', 'Missing'), title: 'Cohere Transcribe 2', languages: COHERE_LANGUAGES },
  ],
  builtin_ai_list_models: [builtin('gemma3:1b')],
  get_voice_models: { models: [{ id: 'deepgram/nova-3', company: 'Deepgram', name: 'Nova-3' }], with_key: [], keys: { place: 'keychain', error: null } },
};
const invoke = mock(async (command: string, _args?: any): Promise<unknown> => answers[command]);
const emit = mock(async (_event: string, _payload?: unknown) => {});
const openSettings = mock((_section?: string) => {});
let config: any;
let section: string | null;
const Pass = ({ children }: { children?: React.ReactNode }) => <>{children}</>;
const Tabs = ({ children }: { onValueChange: (value: string) => void; children?: React.ReactNode }) => <>{children}</>;
const replace = (index: number, parts: object) => mock.module(paths[index], () => ({ ...originals[index], ...parts }));
replace(0, { invoke });
const events = new Map<string, (event: { payload: object }) => void>();
replace(1, { listen: async (name: string, handle: (event: { payload: object }) => void) => { events.set(name, handle); return () => {}; }, emit });
replace(2, { useConfig: () => config });
replace(3, { useSettings: () => ({ section, openSettings }) });
replace(4, { Tabs, TabsList: Pass, TabsTrigger: Pass });
replace(5, { ConfirmationModal: () => null });
replace(6, {
  useLanguageModels: () => ({ options: [{ value: 'haiku', label: 'Claude Haiku' }, { value: 'summary', label: 'As for summaries' }, { value: 'ollama/llama3', label: 'Ollama: llama3' }], load: () => {} }),
  useReceiver: () => (provider: string) => (provider === 'ollama' ? null : 'Anthropic'),
});
replace(7, { usePathname: () => '/meetings' });
const info = mock((_title: string, _options?: { description?: string }) => {});
replace(8, { toast: { info, error: () => {}, success: () => {} } });
const { ModelLibrary } = await import('../../src/components/ModelLibrary');
const { ModelManager } = await import('../../src/components/WhisperModelManager');
const { ParakeetModelManager } = await import('../../src/components/ParakeetModelManager');
const { TinyAsrModelManager } = await import('../../src/components/TinyAsrModelManager');
const { CohereModelManager } = await import('../../src/components/CohereModelManager');
const { DictationContext } = await import('../../src/contexts/DictationContext');

let view: ReactTestRenderer;
let settings: { starred_models: string[] };
let hasDictation: boolean;
const changeSettings = mock((_choice: object) => {});
const show = () => act(async () => {
  view = create(
    <DictationContext.Provider value={{ overview: { supported: hasDictation, settings }, changeSettings } as any}><ModelLibrary /></DictationContext.Provider>,
  );
});
const text = () => JSON.stringify(view.toJSON());
const button = (label: string) => view.root.findAllByType('button').find(({ props }) => props['aria-label'] === label);
const search = (query: string) => act(async () => { view.root.findAllByType('input').find(({ props }) => props.type === 'search')!.props.onChange({ target: { value: query } }); });

beforeEach(() => {
  const storage = new Map<string, string>();
  Object.defineProperty(globalThis, 'localStorage', {
    configurable: true, value: { getItem: (key: string) => storage.get(key) ?? null, setItem: (key: string, value: string) => storage.set(key, value) },
  });
  config = {
    transcriptModelConfig: { provider: 'parakeet', model: 'parakeet-tdt-0.6b-v3-int8' }, setTranscriptModelConfig: mock(() => {}),
    modelConfig: { provider: 'ollama', model: 'llama3', whisperModel: 'small' }, isModelConfigSaved: true, selectedLanguage: 'auto',
    isModelsInSidebar: false, setIsModelsInSidebar: mock(() => {}),
  };
  settings = { starred_models: ['ollama/llama3'] };
  hasDictation = true;
  section = null;
  for (const fn of [invoke, emit, openSettings, changeSettings]) fn.mockClear();
});
afterEach(async () => {
  await act(async () => { view.unmount(); });
  if (originalStorage) Object.defineProperty(globalThis, 'localStorage', originalStorage); else Reflect.deleteProperty(globalThis, 'localStorage');
});

test('all models are on one page, and a search leaves only the lists with a match', async () => {
  await show();
  for (const name of ['Lightning', 'Small', 'English, Russian, Ukrainian', 'gemma3:1b', 'Deepgram Nova-3', 'Claude Haiku', 'Ollama: llama3']) expect(text()).toContain(name);
  // It is no model of its own
  expect(text()).not.toContain('As for summaries');
  await search('russian');
  expect(text()).toContain('TinyASR models');
  // It says that it does not know this language, but that is no match
  for (const gone of ['Cohere models', 'Whisper models', 'Parakeet models', 'Built-in models', 'Deepgram Nova-3', 'Claude Haiku']) expect(text()).not.toContain(gone);
  await search('english only');
  expect(text()).toContain('Compact');
  expect(text()).not.toContain('Lightning');
  await search('whisper large');
  expect(text()).toContain('Large V3');
  expect(text()).not.toContain('TinyASR models');
});

test('a choice here is the choice of the other settings', async () => {
  await show();
  await act(async () => { button('Use Small')!.props.onClick(); });
  expect(config.setTranscriptModelConfig.mock.calls[0][0]({ provider: 'parakeet', model: 'a', apiKey: null })).toEqual({ provider: 'localWhisper', model: 'small', apiKey: null });
  expect(invoke.mock.calls.find(([command]) => command === 'api_save_transcript_config')![1]).toMatchObject({ provider: 'localWhisper', model: 'small' });
  // Looking at the page does not change the model for summaries
  expect(invoke.mock.calls.some(([command]) => command === 'api_save_model_config')).toBe(false);
  await act(async () => { button('Use gemma3:1b')!.props.onClick(); });
  expect(invoke.mock.calls.find(([command]) => command === 'api_save_model_config')![1]).toMatchObject({ provider: 'builtin-ai', model: 'gemma3:1b', apiKey: null });
  expect(emit.mock.calls[0]).toMatchObject(['model-config-updated', { provider: 'builtin-ai', model: 'gemma3:1b' }]);
});

test('a finished download is no choice, unless there is no model yet', async () => {
  const downloads = [
    ['model-download-complete', 'small'], ['parakeet-model-download-complete', 'parakeet-tdt-0.6b-v2-int8'], ['tinyasr-model-download-complete', 'en-ru-uk'],
    ['cohere-model-download-complete', 'transcribe-2'],
  ];
  const finish = () => act(async () => { for (const [event, modelName] of downloads) events.get(event)!({ payload: { modelName } }); });
  await show();
  await finish();
  // They can be for a mode, and the meetings keep their model
  expect(config.setTranscriptModelConfig).not.toHaveBeenCalled();
  expect(invoke.mock.calls.some(([command]) => command === 'api_save_transcript_config')).toBe(false);
  await act(async () => { view.unmount(); });

  config.transcriptModelConfig = { provider: 'parakeet', model: '' };
  await show();
  await finish();
  expect(config.setTranscriptModelConfig).toHaveBeenCalledTimes(4);
  await act(async () => { view.unmount(); });

  // In Settings > Transcription it still is one
  const choose = mock((_model: string) => {});
  const lists = [ModelManager, ParakeetModelManager, TinyAsrModelManager, CohereModelManager].map((List, index) => <List key={index} onModelSelect={choose} autoSave />);
  await act(async () => { view = create(<>{lists}</>); });
  await finish();
  expect(choose.mock.calls.map(([model]) => model).sort()).toEqual(downloads.map(([, model]) => model).sort());
});

test('the models of Cohere say which languages they know, before the download too', async () => {
  await show();
  expect(text()).toContain('Speech in any other language, such as Russian, is written down wrongly.');
  for (const name of ['transcribe-2-nano', 'transcribe-2']) {
    expect(view.root.findAll(({ props }) => props.id === `cohere/${name}` && props.about?.includes('14 languages, not Russian'))).toHaveLength(1);
  }
  for (const query of ['japanese', 'cohere', 'transcribe']) {
    await search(query);
    expect([query, text().includes('Cohere Transcribe 2 Nano')]).toEqual([query, true]);
  }
  await act(async () => { button('Star Cohere Transcribe 2 Nano')!.props.onClick(); });
  expect(changeSettings.mock.calls[0][0]).toEqual({ starred_models: ['ollama/llama3', 'cohere/transcribe-2-nano'] });
});

test('a model of Cohere is downloaded, cancelled, chosen and deleted', async () => {
  config.selectedLanguage = 'ru';
  config.setSelectedLanguage = mock((_code: string) => {});
  await show();
  const called = (command: string) => invoke.mock.calls.filter(([name]) => name === command).map(([, args]) => args);
  const progress = (percent: number, status: string) => act(async () => {
    events.get('cohere-model-download-progress')!({ payload: { modelName: 'transcribe-2', progress: percent, status } });
  });
  await act(async () => { button('Download Cohere Transcribe 2')!.props.onClick(); });
  await progress(42, 'downloading');
  expect(text()).toContain('42%');
  await act(async () => { button('Cancel download of Cohere Transcribe 2')!.props.onClick(); });
  await progress(0, 'cancelled');
  expect(button('Download Cohere Transcribe 2')).toBeDefined();
  expect([called('cohere_download_model'), called('cohere_cancel_download')]).toEqual([[{ modelName: 'transcribe-2' }], [{ modelName: 'transcribe-2' }]]);

  await act(async () => { button('Use Cohere Transcribe 2 Nano')!.props.onClick(); });
  expect(called('api_save_transcript_config')).toEqual([{ provider: 'cohere', model: 'transcribe-2-nano', apiKey: null }]);
  expect(config.setTranscriptModelConfig.mock.calls[0][0]({ provider: 'parakeet', model: 'a' })).toEqual({ provider: 'cohere', model: 'transcribe-2-nano' });
  // It does not know the one of the settings
  expect(config.setSelectedLanguage).toHaveBeenCalledWith('auto');
  expect(info.mock.calls.at(-1)![1]!.description).toContain('Speech in it would be written down wrongly.');
  const row = view.root.find(({ props }) => props.id === 'cohere/transcribe-2-nano' && props.onDelete);
  await act(async () => { row.props.onDelete(); });
  expect(called('cohere_delete_model')).toEqual([{ modelName: 'transcribe-2-nano' }]);
});

test('how long a model stays in the memory is asked only where there is dictation', async () => {
  Object.assign(settings, { keep_model_seconds: 300 });
  await show();
  const list = () => view.root.findAll(({ props }) => props.value === '300' && props.onValueChange);
  await act(async () => { list()[0].props.onValueChange('60'); });
  expect(changeSettings.mock.calls).toEqual([[{ keep_model_seconds: 60 }]]);
  await act(async () => { view.unmount(); });
  hasDictation = false;
  await show();
  expect(list()).toHaveLength(0);
});

test('a list without any model says so', async () => {
  const stored = answers.whisper_get_available_models;
  answers.whisper_get_available_models = [];
  await act(async () => { view = create(<ModelManager />); });
  answers.whisper_get_available_models = stored;
  expect(text()).toContain('No models found');
});

test('a star is kept with the ID that a mode has', async () => {
  await show();
  expect(button('Star Ollama: llama3')!.props['aria-pressed']).toBe(true);
  // Only what a mode can choose
  expect(button('Star Large V3')).toBeUndefined();
  await act(async () => { button('Star Small')!.props.onClick(); });
  expect(changeSettings.mock.calls[0][0]).toEqual({ starred_models: ['ollama/llama3', 'localWhisper/small'] });
  await act(async () => { button('Star Ollama: llama3')!.props.onClick(); });
  expect(changeSettings.mock.calls[1][0]).toEqual({ starred_models: [] });
});

test('companies and this Mac can be looked at alone', async () => {
  await show();
  const choose = (place: string) => act(async () => { view.root.findByType(Tabs).props.onValueChange(place); });
  await choose('companies');
  expect(text()).toContain('Deepgram Nova-3');
  expect(text()).toContain('Claude Haiku');
  for (const gone of ['Whisper models', 'Built-in models', 'Ollama: llama3']) expect(text()).not.toContain(gone);
  await choose('here');
  expect(text()).toContain('Ollama: llama3');
  expect(text()).toContain('Whisper models');
  expect(text()).not.toContain('Deepgram Nova-3');
});

test('without dictation there are no stars and no models for modes', async () => {
  hasDictation = false;
  await show();
  expect(text()).toContain('Whisper models');
  expect(text()).not.toContain('Deepgram');
  expect(button('Star Small')).toBeUndefined();
});
