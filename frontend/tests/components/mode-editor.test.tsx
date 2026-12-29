import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
import { newMode, type DictationMode } from '../../src/lib/dictation';

const paths = ['../../src/contexts/ConfigContext', '../../src/hooks/useShortcutOwner', '@tauri-apps/api/core'];
const originals = await Promise.all(paths.map(async (path) => [path, { ...await import(path) }] as const));
const Nothing = () => null;
const Voice = (_props: { value: string | null; onChange: (model: string | null) => void }) => null;
const parts = ['ClaudeCodeStatus', 'Settings/ShortcutRow', 'Dictation/IconPicker', 'Dictation/VoiceModel'].map((name) => `../../src/components/${name}`);
const originalParts = await Promise.all(parts.map(async (path) => [path, { ...await import(path) }] as const));
const originalWindow = Object.getOwnPropertyDescriptor(globalThis, 'window');
beforeEach(() => { Object.defineProperty(globalThis, 'window', { configurable: true, value: Object.assign(new EventTarget(), { setTimeout, clearTimeout }) }); });
afterAll(() => { for (const [path, exports] of [...originals, ...originalParts]) mock.module(path, () => exports); });

let provider = 'localWhisper';
const NO_KEYS = { claude: null, groq: null, openai: null, openrouter: null };
let keys: Record<string, string | null> = NO_KEYS;
let apiKeysStatus: { place: string; error: string | null } | null = { place: 'keychain', error: null };
let modelConfig: Record<string, unknown> = { provider: 'builtin-ai', model: 'gemma3:1b' };
const lists: Record<string, unknown> = {
  builtin_ai_list_models: [{ name: 'gemma3:1b', status: { type: 'available' } }, { name: 'gemma3:4b', status: { type: 'not_downloaded' } }],
  get_groq_models: [{ id: 'llama-9' }],
};
const asked: string[] = [];
mock.module(paths[0], () => ({
  ...originals[0][1],
  useConfig: () => ({ isModelConfigSaved: true, modelConfig, modelOptions: { ollama: ['llama3.2'] }, providerApiKeys: keys, apiKeysStatus, transcriptModelConfig: { provider, model: 'large-v3' } }),
}));
mock.module(paths[1], () => ({ ...originals[1][1], useShortcutOwner: () => () => null }));
mock.module(paths[2], () => ({ ...originals[2][1], invoke: async (command: string) => { asked.push(command); return lists[command] ?? []; } }));
mock.module(parts[0], () => ({ ...originalParts[0][1], ClaudeCodeStatus: Nothing }));
mock.module(parts[1], () => ({ ...originalParts[1][1], ShortcutRow: Nothing }));
mock.module(parts[2], () => ({ ...originalParts[2][1], IconPicker: Nothing }));
mock.module(parts[3], () => ({ ...originalParts[3][1], VoiceModelRows: Voice }));
const { ModeEditor } = await import('../../src/components/Dictation/ModeEditor');
const { SearchSelect } = await import('../../src/components/SearchSelect');

let view: ReactTestRenderer;
let mode: DictationMode;
const show = async (next: DictationMode) => {
  mode = next;
  const draw = () => <ModeEditor mode={mode} others={[]} onDelete={() => {}} onChange={async (changed) => { mode = changed; return true; }} />;
  await act(async () => { view = create(draw()); });
  return () => act(async () => { view.update(draw()); });
};
const text = () => JSON.stringify(view.toJSON());
const choice = (label: string) => view.root.findAllByType(SearchSelect).find(({ props }) => props.label === label)!.props;
const languages = () => choice('Language').options as Array<{ value: string; label: string }>;
afterEach(async () => {
  await act(async () => { view.unmount(); });
  provider = 'localWhisper';
  keys = NO_KEYS;
  apiKeysStatus = { place: 'keychain', error: null };
  modelConfig = { provider: 'builtin-ai', model: 'gemma3:1b' };
  asked.length = 0;
  if (originalWindow) Object.defineProperty(globalThis, 'window', originalWindow);
  else Reflect.deleteProperty(globalThis, 'window');
});

test('a mode has all languages of Whisper and their spellings', async () => {
  await show(newMode('message', 'id'));
  const codes = languages().map(({ value }) => value);
  for (const code of ['default', 'auto', 'auto-translate', 'da', 'ro', 'kk', 'en-GB', 'zh-Hant']) expect(codes.filter((other) => other === code)).toHaveLength(1);
  await act(async () => { choice('Language').onChange('en-GB'); });
  expect(mode.language).toBe('en-GB');
  await act(async () => { choice('Language').onChange('default'); });
  expect(mode.language).toBeNull();
});

test('a spelling says when it needs a language model', async () => {
  await show({ ...newMode('voice_to_text', 'id'), language: 'en-GB' });
  expect(text()).toContain('British spelling needs a preset with a language model.');
  await act(async () => { view.unmount(); });
  await show({ ...newMode('message', 'id'), language: 'en-GB' });
  expect(text()).not.toContain('British spelling needs');
});

test('Parakeet is not told a language', async () => {
  provider = 'parakeet';
  await show(newMode('message', 'id'));
  expect(choice('Language').disabled).toBe(true);
  expect(languages().map(({ value }) => value)).toEqual(['default', 'auto']);
});

test('the languages are those of the model of the mode', async () => {
  provider = 'parakeet';
  const update = await show({ ...newMode('voice_to_text', 'id'), voice_model: 'localWhisper/small', language: 'auto-translate' });
  expect(languages().map(({ value }) => value)).toContain('auto-translate');
  expect(languages().map(({ value }) => value)).toContain('ru');
  // Its fast models cannot translate
  await act(async () => { view.root.findByType(Voice).props.onChange('localWhisper/large-v3-turbo'); });
  expect(mode).toMatchObject({ voice_model: 'localWhisper/large-v3-turbo', language: null });
  await update();
  expect(languages().map(({ value }) => value)).not.toContain('auto-translate');
  await act(async () => { choice('Language').onChange('ru'); });
  await act(async () => { view.root.findByType(Voice).props.onChange(null); });
  expect(mode.voice_model).toBeNull();
});

test('a mode can have any language model that is there', async () => {
  keys = { ...NO_KEYS, groq: 'secret' };
  const update = await show(newMode('message', 'id'));
  const models = () => (choice('Language model').options as Array<{ value: string; label: string }>);
  // The companies are not asked before the list is opened
  expect(asked.filter((command) => command.startsWith('get_') || command.startsWith('builtin'))).toEqual([]);
  await act(async () => { await choice('Language model').onOpen(); });
  expect(asked).toContain('get_groq_models');
  expect(asked).not.toContain('get_openai_models');
  expect(models().map(({ value }) => value)).toEqual(['opus', 'sonnet', 'haiku', 'fable', 'summary', 'builtin-ai/gemma3:1b', 'ollama/llama3.2', 'groq/llama-9']);
  expect(models().at(-1)!.label).toBe('Groq: llama-9');
  await act(async () => { choice('Language model').onChange('groq/llama-9'); });
  expect(mode.language_model).toBe('groq/llama-9');
  await update();
  expect(text()).toContain('Your words are sent to Groq.');
  expect(text()).not.toContain('Haiku answers fastest.');
});

test('it says where the words go, and when there is no key', async () => {
  const said = async (language_model: string) => {
    await show({ ...newMode('super', 'id'), language_model });
    const shown = text();
    await act(async () => { view.unmount(); });
    return shown;
  };
  expect(await said('ollama/llama3.2')).toContain('Runs on this computer.');
  modelConfig = { ...modelConfig, ollamaEndpoint: 'http://studio.local:11434' };
  expect(await said('ollama/llama3.2')).toContain('Your words and the context are sent to studio.local.');
  expect(await said('custom-openai/any')).toContain('sent to your custom server.');
  expect(await said('openai/gpt-4o')).toContain('There is no key for OpenAI');
  apiKeysStatus = { place: 'keychain', error: 'Not allowed.' };
  expect(await said('openai/gpt-4o')).toContain('The API keys could not be read');
  apiKeysStatus = null;
  expect(await said('openai/gpt-4o')).toContain('Waiting for the macOS keychain');
  expect(await said('summary')).toContain('Built-in AI: gemma3:1b. Runs on this computer. Change it in Settings > Summary.');
  await show(newMode('message', 'id'));
});

test('a greeting that was not said is a choice of mails, and off at first', async () => {
  const update = await show(newMode('mail', 'id'));
  const choice = () => view.root.findAllByProps({ id: 'mode-greets', role: 'switch' })[0];
  expect(choice().props['aria-checked']).toBe(false);
  expect(view.root.findAllByProps({ id: 'mode-closing' })).toHaveLength(0);
  await act(async () => { view.root.findByProps({ id: 'mode-greets' }).props.onCheckedChange(true); });
  expect(mode.always_greets).toBe(true);
  await update();
  expect(text()).toContain('The language model gets it.');
  await act(async () => { view.unmount(); });
  await show(newMode('note', 'id'));
  expect(choice()).toBeUndefined();
});

test('the text around the cursor is a choice, and off at first', async () => {
  const choice = (id: string) => view.root.findAllByProps({ id: `mode-${id}`, role: 'switch' })[0];
  const update = await show(newMode('super', 'id'));
  expect(choice('window').props['aria-checked']).toBe(false);
  // Super sees the others anyway
  expect(choice('application')).toBeUndefined();
  for (const part of ['the text after the cursor', 'the recipient of a mail', 'Password fields are never read', 'kept with the dictation in the history']) expect(text()).toContain(part);
  await act(async () => { view.root.findByProps({ id: 'mode-window' }).props.onCheckedChange(true); });
  await update();
  expect(mode.context).toEqual({ application: true, window: true, copied_text: true, selected_text: true });
  await act(async () => { view.unmount(); });
  // It belongs to the application
  const updateCustom = await show(newMode('custom', 'id'));
  expect(choice('window')).toBeUndefined();
  await act(async () => { view.root.findByProps({ id: 'mode-application' }).props.onCheckedChange(true); });
  await updateCustom();
  expect(choice('window')).toBeDefined();
  await act(async () => { view.unmount(); });
  await show(newMode('message', 'id'));
  expect(text()).not.toContain('What the language model may see');
});

test('own instructions tell which parts they can name', async () => {
  await show(newMode('custom', 'id'));
  for (const part of ['“dictation”', '“application”', '“selected text”', '“copied text”']) expect(text()).toContain(part);
});
