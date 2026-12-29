import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
import { newMode, withTuning, type DictationMode } from '../../src/lib/dictation';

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
let selectedLanguage = 'auto';
const NO_KEYS = { claude: null, groq: null, openai: null, openrouter: null, gemini: null, grok: null };
let keys: Record<string, string | null> = NO_KEYS;
let apiKeysStatus: { place: string; error: string | null } | null = { place: 'keychain', error: null };
let modelConfig: Record<string, unknown> = { provider: 'builtin-ai', model: 'gemma3:1b' };
const lists: Record<string, unknown> = {
  builtin_ai_list_models: [{ name: 'gemma3:1b', status: { type: 'available' } }, { name: 'gemma3:4b', status: { type: 'not_downloaded' } }],
  get_groq_models: [{ id: 'llama-9' }],
  get_grok_models: [{ id: 'grok-9' }],
};
const asked: string[] = [];
mock.module(paths[0], () => ({
  ...originals[0][1],
  useConfig: () => ({ isModelConfigSaved: true, modelConfig, modelOptions: { ollama: ['llama3.2'] }, providerApiKeys: keys, apiKeysStatus, transcriptModelConfig: { provider, model: 'large-v3' }, selectedLanguage }),
}));
mock.module(paths[1], () => ({ ...originals[1][1], useShortcutOwner: () => () => null }));
mock.module(paths[2], () => ({ ...originals[2][1], invoke: async (command: string) => { asked.push(command); return lists[command] ?? []; } }));
mock.module(parts[0], () => ({ ...originalParts[0][1], ClaudeCodeStatus: Nothing }));
mock.module(parts[1], () => ({ ...originalParts[1][1], ShortcutRow: Nothing }));
mock.module(parts[2], () => ({ ...originalParts[2][1], IconPicker: Nothing }));
mock.module(parts[3], () => ({ ...originalParts[3][1], VoiceModelRows: Voice }));
const { ModeEditor } = await import('../../src/components/Dictation/ModeEditor');
const { readyLanguageModel } = await import('../../src/components/Dictation/languageModel');
const { SearchSelect } = await import('../../src/components/SearchSelect');

let view: ReactTestRenderer;
let mode: DictationMode;
const show = async (next: DictationMode, isNew = false) => {
  mode = next;
  const draw = () => <ModeEditor mode={mode} isNew={isNew} others={[]} onDelete={() => {}} onChange={async (changed) => { mode = changed; return true; }} />;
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

test('the older Parakeet says that it knows only English', async () => {
  await show({ ...newMode('voice_to_text', 'id'), voice_model: 'parakeet/parakeet-tdt-0.6b-v2-int8' });
  expect(text()).toContain('This voice model knows only English.');
  await act(async () => { view.unmount(); });
  await show({ ...newMode('voice_to_text', 'id'), voice_model: 'parakeet/parakeet-tdt-0.6b-v3-int8' });
  expect(text()).toContain('This transcription model detects it by itself.');
});

test('a model of Cohere offers its languages, and shows one that it does not know', async () => {
  await show({ ...newMode('voice_to_text', 'id'), voice_model: 'cohere/transcribe-2-nano', language: 'ru' });
  const offered = languages().map(({ value }) => value);
  expect(offered).toContain('ja');
  expect(offered).toContain('zh-Hant');
  expect(offered).not.toContain('uk');
  expect(languages().find(({ value }) => value === 'ru')!.label).toBe('Russian (not in this model)');
  expect(text()).toContain('This voice model knows only 14 languages, not Russian.');
  await act(async () => { view.unmount(); });
  await show({ ...newMode('voice_to_text', 'id'), voice_model: 'cohere/transcribe-2-nano', language: 'zh-Hant' });
  expect(text()).toContain('Cohere may still write Simplified characters.');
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

test('a greeting that was not said is a choice of mails, on in a new one and off in one of an earlier version', async () => {
  const choice = () => view.root.findAllByProps({ id: 'mode-greets', role: 'switch' })[0];
  await show(newMode('mail', 'id'));
  expect(choice().props['aria-checked']).toBe(true);
  await act(async () => { view.unmount(); });
  const update = await show({ ...newMode('mail', 'id'), always_greets: false });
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

test('the tone is a slider that says the name of its step', async () => {
  const slider = () => view.root.findByProps({ id: 'mode-tone', type: 'range' }).props;
  const move = (step: number) => act(async () => { slider().onChange({ target: { value: String(step) } }); });
  const update = await show(newMode('note', 'id'));
  expect(slider()).toMatchObject({ min: 0, max: 4, step: 1, value: 2, 'aria-valuetext': 'As spoken', 'aria-describedby': 'mode-tone-about', disabled: false });
  const names: string[] = [];
  const examples = new Set<string>();
  for (const step of [0, 1, 2, 3, 4]) {
    await move(step);
    await update();
    names.push(`${mode.tone}: ${slider()['aria-valuetext']}`);
    examples.add(view.root.findAll(({ type, props }) => type === 'span' && String(props.className).includes('text-ink-soft'))[0].props.children.join(''));
  }
  expect(names).toEqual(['casual: Casual', 'relaxed: Relaxed', 'neutral: As spoken', 'polite: Polite', 'formal: Formal']);
  expect(examples.size).toBe(5);
  expect([...examples][0]).toMatch(/^“hey anna.*”$/);
  await act(async () => { view.unmount(); });

  // With light corrections the words stay, and with them the tone. The own choice is not lost.
  await show({ ...newMode('message', 'id'), tone: 'formal', polish: 'light' });
  expect(slider()).toMatchObject({ value: 2, disabled: true });
  expect(mode.tone).toBe('formal');
  await act(async () => { view.unmount(); });
  await show(newMode('super', 'id'));
  expect(view.root.findAllByProps({ id: 'mode-tone' })).toHaveLength(0);
});

test('it is told how much of the computer the language model sees', async () => {
  await show(newMode('custom', 'id'));
  for (const part of ['your name, the name of this Mac and the time', 'or in the 3 seconds before']) expect(text()).toContain(part);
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

test('a new Super mode asks once whether it may see the text around the cursor', async () => {
  const click = (label: string) => act(async () => { view.root.findAll((node) => node.type === 'button' && node.props.children === label)[0].props.onClick(); });
  const isAsking = () => text().includes('Should it also see the text around the cursor?');
  const switches = () => view.root.findAll((node) => node.type === 'button' && node.props.id === 'mode-window');
  let update = await show(newMode('super', 'id'), true);
  expect(isAsking()).toBe(true);
  expect(switches()).toHaveLength(0);
  for (const part of ['the recipient of a mail', 'Password fields are never read', 'sent to Anthropic through your Claude account']) expect(text()).toContain(part);
  // Nothing is on before the answer
  expect(mode.context.window).toBe(false);
  await click('No');
  expect([isAsking(), mode.context.window, switches().length]).toEqual([false, false, 1]);
  await act(async () => { view.unmount(); });

  update = await show(newMode('super', 'id'), true);
  await click('Yes, let it see this');
  await update();
  expect([isAsking(), mode.context.window, switches()[0].props['aria-checked']]).toEqual([false, true, true]);
  await act(async () => { view.unmount(); });

  // It says where this goes with another model
  await show({ ...newMode('super', 'id'), language_model: 'ollama/llama3.2' }, true);
  expect(text()).toContain('Runs on this computer.');
  expect(text()).not.toContain('sent to Anthropic');
  await act(async () => { view.unmount(); });
  // A mode that is there is not asked about
  await show(newMode('super', 'id'));
  expect(isAsking()).toBe(false);
});

test('a mode that becomes Super asks too', async () => {
  const update = await show(newMode('message', 'id'));
  const choosePreset = (preset: string) => act(async () => {
    view.root.findAll((node) => typeof node.props.onValueChange === 'function' && node.props.value === mode.preset)[0].props.onValueChange(preset);
  });
  await choosePreset('super');
  await update();
  expect(text()).toContain('Should it also see the text around the cursor?');
  expect(mode).toMatchObject({ preset: 'super', context: { window: false } });
  await choosePreset('custom');
  await update();
  expect(text()).not.toContain('Should it also');
});

test('the vocabulary goes to a company that charges for it only by choice', async () => {
  const choice = () => view.root.findAllByProps({ id: 'mode-words', role: 'switch' })[0];
  await show({ ...newMode('message', 'id'), voice_model: 'deepgram/nova-3' });
  expect(choice()).toBeUndefined();
  await act(async () => { view.unmount(); });
  await show({ ...newMode('message', 'id'), voice_model: 'elevenLabs/scribe_v3' });
  expect(choice().props['aria-checked']).toBe(false);
  expect(text()).toContain('charges 20% more');
  await act(async () => { view.root.findByProps({ id: 'mode-words' }).props.onCheckedChange(true); });
  expect(mode.paid_words).toBe(true);
});

test('a mode can have live text of its own', async () => {
  const update = await show(newMode('message', 'id'));
  const live = () => view.root.findAll((node) => typeof node.props.onValueChange === 'function' && node.findAllByProps({ id: 'mode-live' }).length > 0).at(-1)!.props;
  expect(live().value).toBe('default');
  await act(async () => { live().onValueChange('false'); });
  expect(mode.live_text).toBe(false);
  await update();
  expect(live().value).toBe('false');
  await act(async () => { live().onValueChange('default'); });
  expect(mode.live_text).toBeNull();
});

test('the live text says when a company gets the sound at once, and what that costs', async () => {
  const shown = async (change: Partial<DictationMode>) => {
    await show({ ...newMode('message', 'id'), ...change });
    const all = text();
    await act(async () => { view.unmount(); });
    return all;
  };
  for (const [voice_model, company] of [['deepgram/nova-3', 'Deepgram'], ['deepgram/nova-3-medical', 'Deepgram'], ['elevenLabs/scribe_v3', 'ElevenLabs']]) {
    const all = await shown({ voice_model });
    for (const part of [`${company} then gets the sound meanwhile`, 'also if you discard the dictation', 'about 10% more']) expect(all).toContain(part);
    // Then the whole sound is needed, and the words come from this Mac
    for (const change of [{ speakers: true }, { system_sound: true }]) expect(await shown({ voice_model, ...change })).toContain('This costs battery.');
  }
  // In a stream Nova-3 finds the language only with its dearer model
  const dearer = 'or up to 35% as long as no language is chosen';
  expect(await shown({ voice_model: 'deepgram/nova-3' })).toContain(dearer);
  for (const change of [{ voice_model: 'deepgram/nova-3', language: 'ru' }, { voice_model: 'elevenLabs/scribe_v3' }]) expect(await shown(change)).not.toContain(dearer);
  selectedLanguage = 'ru';
  expect(await shown({ voice_model: 'deepgram/nova-3' })).not.toContain(dearer);
  const tuned = (language: string) => withTuning({ ...newMode('message', 'id'), sites: ['example.com'] }, 'example.com', { language });
  expect(await shown({ ...tuned('auto'), voice_model: 'deepgram/nova-3' })).toContain(dearer);
  expect(await shown({ ...tuned('de'), voice_model: 'deepgram/nova-3' })).not.toContain(dearer);
  expect(await shown({ voice_model: 'deepgram/nova-3', language: 'auto' })).toContain(dearer);
  selectedLanguage = 'auto';
  for (const voice_model of [null, 'localWhisper/small', 'openai/gpt-transcribe', 'groq/whisper-large-v3']) {
    const all = await shown({ voice_model });
    expect(all).toContain('This costs battery.');
    expect(all).not.toContain('gets the sound meanwhile');
  }
  await show(newMode('message', 'id'));
});

test('Gemini and Grok are there with a key, and it says who gets the words', async () => {
  keys = { ...NO_KEYS, gemini: 'secret', grok: 'secret' };
  await show({ ...newMode('message', 'id'), language_model: 'gemini/gemini-3.8-flash' });
  expect(text()).toContain('Your words are sent to Google.');
  await act(async () => { await choice('Language model').onOpen(); });
  const values = (choice('Language model').options as Array<{ value: string }>).map(({ value }) => value);
  // Nobody has answered for Gemini, so some names are known anyway
  expect(values).toContain('gemini/gemini-3.5-flash-lite');
  expect(values.filter((value) => value.startsWith('grok/'))).toEqual(['grok/grok-9']);
  await act(async () => { view.unmount(); });
  await show({ ...newMode('message', 'id'), language_model: 'grok/grok-9' });
  expect(text()).toContain('Your words are sent to xAI.');
});

test('only a model that is ready is offered in the setup', async () => {
  const known = { ...lists };
  expect(await readyLanguageModel()).toBe('builtin-ai/gemma3:1b');
  lists.builtin_ai_list_models = [];
  lists.get_claude_code_status = { installed: true, signed_in: false };
  expect(await readyLanguageModel()).toBeNull();
  lists.get_claude_code_status = { installed: true, signed_in: true };
  expect(await readyLanguageModel()).toBe('haiku');
  for (const name of Object.keys(lists)) delete lists[name];
  Object.assign(lists, known);
  await show(newMode('message', 'id'));
});

test('own instructions tell which parts they can name', async () => {
  await show(newMode('custom', 'id'));
  for (const part of ['“dictation”', '“application”', '“selected text”', '“copied text”']) expect(text()).toContain(part);
});

const SLACK = 'com.tinyspeck.slackmacgap';
const button = (label: RegExp) => view.root.findAll((node) => node.type === 'button' && label.test(String(node.props['aria-label'] ?? node.props.title ?? node.props.children)))[0];
const press = (label: RegExp) => act(async () => { button(label).props.onClick(); });
/** The choices of a place, by the end of their IDs */
const tuning = (id: string) => view.root.findAll((node) => typeof node.props.onValueChange === 'function' && node.findAllByProps({ id: `tuning-${id}` }).length > 0).at(-1)?.props;
const words = () => view.root.findAllByProps({ id: 'tuning-instructions' }).find(({ type }) => type === 'textarea')?.props;

test('a click on a place shows what can differ there, at first as in the mode', async () => {
  lists.list_programs = [{ id: SLACK, name: 'Slack' }];
  const places: Partial<DictationMode> = { apps: [SLACK], sites: ['example.com'], categories: ['messages'] };
  const shown = () => ['polish', 'tone', 'paste', 'capital'].map((id) => tuning(id)?.value);
  for (const [preset, expected] of [
    ['message', ['mode', 'mode', 'mode', 'mode']], ['mail', [undefined, 'mode', 'mode', 'mode']], ['custom', [undefined, undefined, 'mode', 'mode']], ['voice_to_text', [undefined, undefined, 'mode', 'mode']],
  ] as const) {
    await show({ ...newMode(preset, 'id'), ...places });
    expect(text()).not.toContain('Only what you choose here');
    await press(/for Slack$/);
    expect([preset, ...shown()]).toEqual([preset, ...expected]);
    expect([preset, words()?.value, words()?.maxLength]).toEqual(preset === 'voice_to_text' ? [preset, undefined, undefined] : [preset, '', 500]);
    expect(choice('Language in Slack').value).toBe('mode');
    expect(choice('Language in Slack').options.slice(0, 2).map(({ label }: { label: string }) => label)).toEqual(['As in the mode', 'Auto-detect']);
    expect(button(/for Slack$/).props['aria-expanded']).toBe(true);
    await press(/for All messengers$/);
    expect(choice('Language in all messengers')).toBeDefined();
    await press(/for All messengers$/);
    expect(shown()).toEqual([undefined, undefined, undefined, undefined]);
    await act(async () => { view.unmount(); });
  }
  delete lists.list_programs;
  await show(newMode('message', 'id'));
});

test('the next mode has the names of its apps at once', async () => {
  lists.list_programs = [{ id: SLACK, name: 'Slack' }];
  await show({ ...newMode('message', 'id'), apps: [SLACK] });
  await act(async () => { view.unmount(); });
  // The list of this one never comes
  lists.list_programs = new Promise(() => {});
  await show({ ...newMode('note', 'other'), apps: [SLACK] });
  delete lists.list_programs;
  expect(button(/for Slack$/)).toBeDefined();
});

test('a place is tuned value by value, and shows it until all are as in the mode', async () => {
  const update = await show({ ...newMode('message', 'id'), apps: [SLACK], sites: ['example.com'] });
  const signs = () => view.root.findAll((node) => node.type === 'span' && node.props.children === 'tuned').length;
  await press(/for example.com$/);
  for (const [id, value, expected] of [['tone', 'formal', { tone: 'formal' }], ['polish', 'heavy', { polish: 'heavy' }], ['paste', 'false', { auto_paste: false }], ['capital', 'true', { fit_capital: true }]] as const) {
    await act(async () => { tuning(id)!.onValueChange(value); });
    expect(mode.tunings['example.com']).toMatchObject(expected);
    await update();
    expect(tuning(id)!.value).toBe(value);
  }
  await act(async () => { choice('Language in example.com').onChange('de'); });
  await update();
  // The mode itself is as before, and so is the other place
  expect(mode).toMatchObject({ tone: 'neutral', polish: 'standard', language: null, auto_paste: null, fit_capital: true });
  expect([signs(), Object.keys(mode.tunings)]).toEqual([1, ['example.com']]);
  await act(async () => { tuning('tone')!.onValueChange('mode'); });
  await update();
  expect(mode.tunings['example.com']).toEqual({ tone: null, polish: 'heavy', language: 'de', auto_paste: false, fit_capital: true, instructions: '' });
  // With light corrections the words stay, and with them the tone
  expect(tuning('tone')!.disabled).toBe(false);
  await act(async () => { tuning('polish')!.onValueChange('light'); });
  await update();
  expect(tuning('tone')!.disabled).toBe(true);
  await press(/^All as in the mode$/);
  await update();
  expect([mode.tunings, signs()]).toEqual([{}, 0]);
  expect(button(/^All as in the mode$/)).toBeUndefined();
});

test('words for a place are saved there when another one is opened, and go with it', async () => {
  const update = await show({ ...newMode('message', 'id'), apps: [SLACK], sites: ['example.com'] });
  await press(/for example.com$/);
  await act(async () => { words()!.onChange({ target: { value: ' No greeting. ' } }); });
  await press(new RegExp(`for ${SLACK}$`));
  await update();
  expect(mode.tunings).toMatchObject({ 'example.com': { instructions: 'No greeting.' } });
  expect([Object.keys(mode.tunings), words()!.value]).toEqual([['example.com'], '']);
  await press(/^Remove example.com$/);
  expect([mode.apps, mode.sites, mode.tunings]).toEqual([[SLACK], [], {}]);
  // Also if the field was not left before that
  await update();
  await act(async () => { words()!.onChange({ target: { value: 'Short.' } }); });
  await press(new RegExp(`^Remove ${SLACK}$`));
  await update();
  expect([mode.apps, mode.tunings]).toEqual([[], {}]);
});

test('a place keeps no translation that its voice model cannot do', async () => {
  const translated = { tone: null, polish: null, language: 'auto-translate', auto_paste: false, fit_capital: null, instructions: '' };
  const update = await show({ ...newMode('voice_to_text', 'id'), voice_model: 'localWhisper/small', language: 'ru', sites: ['example.com'], tunings: { 'example.com': translated } });
  await act(async () => { view.root.findByType(Voice).props.onChange('localWhisper/medium'); });
  await update();
  expect(mode.tunings['example.com']).toEqual(translated);
  await act(async () => { view.root.findByType(Voice).props.onChange('localWhisper/large-v3-turbo'); });
  expect(mode).toMatchObject({ language: 'ru', tunings: { 'example.com': { ...translated, language: null } } });
});

test('a language cannot be chosen for a place if the voice model takes none', async () => {
  provider = 'parakeet';
  await show({ ...newMode('voice_to_text', 'id'), sites: ['example.com'] });
  await press(/for example.com$/);
  expect(choice('Language in example.com').disabled).toBe(true);
});
