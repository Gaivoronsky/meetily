import React from 'react';
import { afterAll, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const originalCore = { ...await import('@tauri-apps/api/core') };
const originalEvent = { ...await import('@tauri-apps/api/event') };
const originalDialog = { ...await import('../../src/components/ui/dialog') };
const originalSonner = { ...await import('sonner') };
const originalConfig = { ...await import('../../src/contexts/ConfigContext') };
afterAll(() => {
  mock.module('@tauri-apps/api/core', () => originalCore);
  mock.module('@tauri-apps/api/event', () => originalEvent);
  mock.module('../../src/components/ui/dialog', () => originalDialog);
  mock.module('sonner', () => originalSonner);
  mock.module('../../src/contexts/ConfigContext', () => originalConfig);
});

let isCall = true;
let withKey: string[] = [];
let tinyAsr: unknown[] = [];
let cohere: unknown[] = [];
const voiceModels = [
  { id: 'deepgram/nova-3', company: 'Deepgram', name: 'Nova-3' }, { id: 'groq/whisper-large-v3', company: 'Groq', name: 'Whisper v3' },
];
const invoke = mock(async (command: string, _args?: Record<string, unknown>): Promise<unknown> => {
  if (command === 'has_separate_tracks') return isCall;
  if (command === 'get_voice_models') return { models: voiceModels, with_key: withKey };
  if (command === 'parakeet_get_available_models') return [{ name: 'v3', size_mb: 670, status: 'Available' }];
  if (command === 'tinyasr_get_available_models') return tinyAsr;
  if (command === 'cohere_get_available_models') return cohere;
  return command.endsWith('_get_available_models') ? [] : null;
});
const listeners: Record<string, (event: { payload: unknown }) => unknown> = {};
const listen = async (name: string, listener: (event: { payload: unknown }) => unknown) => {
  listeners[name] = listener;
  return () => {};
};
const Pass = ({ children }: { children?: React.ReactNode }) => <>{children}</>;
mock.module('@tauri-apps/api/core', () => ({ ...originalCore, invoke }));
mock.module('@tauri-apps/api/event', () => ({ ...originalEvent, listen }));
// The real dialog needs a browser to open
mock.module('../../src/components/ui/dialog', () => ({
  ...originalDialog,
  Dialog: ({ open, children }: { open: boolean; children: React.ReactNode }) => (open ? <>{children}</> : null),
  DialogContent: Pass, DialogHeader: Pass, DialogTitle: Pass, DialogDescription: Pass, DialogFooter: Pass,
}));
const transcriptModelConfig = { provider: 'parakeet', model: 'v3' };
mock.module('../../src/contexts/ConfigContext', () => ({
  ...originalConfig, useConfig: () => ({ selectedLanguage: 'auto', transcriptModelConfig }),
}));
const warning = mock((_title: string, _options?: { description?: string }) => {});
const success = mock((_title: string) => {});
mock.module('sonner', () => ({ ...originalSonner, toast: { success, warning, info: () => {} } }));
const { SelectContent, SelectItem } = await import('../../src/components/ui/select');
const { LanguageRow, ModelRow } = await import('../../src/components/shared/TranscriptionOptions');
const { RetranscribeDialog } = await import('../../src/components/MeetingDetails/RetranscribeDialog');

async function show(withSpeakers = true, hasSpeakers = false): Promise<ReactTestRenderer> {
  let view!: ReactTestRenderer;
  await act(async () => {
    view = create(<RetranscribeDialog open onOpenChange={() => {}} meetingId="m" meetingFolderPath="/meetings/m" withSpeakers={withSpeakers} hasSpeakers={hasSpeakers} />);
  });
  return view;
}
const alone = (view: ReactTestRenderer) => view.root.findAll((node) => node.props.id === 'user-alone' && node.props.onCheckedChange)[0];
async function started(view: ReactTestRenderer): Promise<Record<string, unknown>> {
  await act(async () => { view.root.find((node) => node.type === 'button' && node.props.id === 'start-retranscription').props.onClick(); });
  return invoke.mock.calls.find(([command]) => command === 'start_retranscription_command')![1]!;
}
/** The closed list is not drawn, so its choices are read from what it was given */
function choices(node: React.ReactNode): string[] {
  return React.Children.toArray(node).flatMap((child) => {
    if (!React.isValidElement<{ value?: string; children?: React.ReactNode }>(child)) return [];
    return child.type === SelectItem ? [child.props.value!] : choices(child.props.children);
  });
}
const models = (view: ReactTestRenderer) => view.root.findByType(ModelRow);
const offered = (view: ReactTestRenderer) => choices(models(view).findByType(SelectContent).props.children);
const choose = (view: ReactTestRenderer, key: string) => act(async () => { models(view).props.onChange(key); });
const text = (view: ReactTestRenderer) => JSON.stringify(view.toJSON());
beforeEach(() => {
  isCall = true;
  withKey = [];
  tinyAsr = [];
  cohere = [];
  invoke.mockClear();
});

test('in a call the microphone is the user, unless somebody else was in the room', async () => {
  const view = await show();
  expect(invoke.mock.calls).toContainEqual(['has_separate_tracks', { meetingFolderPath: '/meetings/m' }]);
  expect(alone(view).props.checked).toBe(true);
  expect(await started(view)).toMatchObject({ identifySpeakers: true, isUserAlone: true });

  invoke.mockClear();
  const other = await show();
  await act(async () => { alone(other).props.onCheckedChange(false); });
  expect(await started(other)).toMatchObject({ identifySpeakers: true, isUserAlone: false });
});

test('the question is only there if the recording can answer it', async () => {
  expect(alone(await show(false))).toBeUndefined();
  isCall = false;
  expect(alone(await show())).toBeUndefined();
});

test('it says what becomes of the speakers', async () => {
  expect(text(await show(false))).not.toContain('names');
  const view = await show(false, true);
  expect(text(view)).toContain('The speakers and their names stay.');
  await act(async () => { view.root.find((node) => node.props.id === 'identify-speakers' && node.props.onCheckedChange).props.onCheckedChange(true); });
  expect(text(view)).toContain('Speakers keep their names where they are recognized again.');
  expect(text(view)).not.toContain('The speakers and their names stay.');
});

test('the sound stays here unless a company is chosen for this meeting', async () => {
  expect(offered(await show())).toEqual(['parakeet:v3']);

  withKey = ['deepgram'];
  const view = await show();
  expect(offered(view)).toEqual(['parakeet:v3', 'company:deepgram/nova-3']);
  expect(text(view)).not.toContain('Deepgram');
  expect(await started(view)).toMatchObject({ provider: 'parakeet', model: 'v3', companyModel: null });
});

test('it says which company gets the sound, and what happens if that fails', async () => {
  withKey = ['deepgram', 'groq'];
  const view = await show();
  await choose(view, 'company:groq/whisper-large-v3');
  await choose(view, 'company:deepgram/nova-3');
  expect(text(view)).toContain('The sound of everybody in this meeting is sent to Deepgram');
  expect(text(view)).toContain('If Deepgram fails, Parakeet: v3 writes the text on this computer.');
  expect(text(view)).toContain('Send to Deepgram');
  expect(await started(view)).toMatchObject({ companyModel: 'deepgram/nova-3', provider: 'parakeet', model: 'v3' });

  const payload = { meeting_id: 'm', segments_count: 1, duration_seconds: 1, language: null };
  await act(async () => { await listeners['retranscription-complete']({ payload: { ...payload, note: 'Deepgram was not reached.' } }); });
  expect(warning.mock.calls[0][1]?.description).toBe('Deepgram was not reached.');
  expect(success).not.toHaveBeenCalled();
  await act(async () => { await listeners['retranscription-complete']({ payload: { ...payload, note: null } }); });
  expect(success).toHaveBeenCalledTimes(1);
});

test('only the button sends the sound, not a click on the text about it', async () => {
  withKey = ['deepgram'];
  const view = await show();
  await choose(view, 'company:deepgram/nova-3');
  const button = view.root.find((node) => node.type === 'button' && node.props.id === 'start-retranscription');
  expect(view.root.findAll((node) => node.type === 'label' && node.props.htmlFor === button.props.id)).toEqual([]);
  const about = (button.props['aria-describedby'] as string).split(' ')
    .map((id) => view.root.find((node) => typeof node.type === 'string' && node.props.id === id).props.children);
  expect(about.join(' ')).toContain('is sent to Deepgram It leaves this computer');
});

test('no model on this computer is promised that does not know the language', async () => {
  withKey = ['deepgram'];
  tinyAsr = [{ name: 'en-ru-uk', title: 'English, Russian, Ukrainian', size_mb: 38, status: 'Available', languages: ['en', 'ru', 'uk'] }];
  const view = await show();
  await choose(view, 'tinyasr:en-ru-uk');
  await choose(view, 'company:deepgram/nova-3');
  const language = (code: string) => act(async () => { view.root.findByType(LanguageRow).props.onChange(code); });
  expect(text(view)).toContain('If Deepgram fails, TinyASR: English, Russian, Ukrainian writes the text on this computer.');
  await language('de');
  expect(text(view)).toContain('If Deepgram fails, the current transcript stays.');
  await language('ru');
  expect(text(view)).toContain('writes the text on this computer.');
});

const nano = { name: 'transcribe-2-nano', title: 'Cohere Transcribe 2 Nano', size_mb: 546, status: 'Available', languages: ['de', 'en'] };

test('Cohere is chosen already if it is the one of the settings', async () => {
  cohere = [nano];
  const stored = { ...transcriptModelConfig };
  Object.assign(transcriptModelConfig, { provider: 'cohere', model: 'transcribe-2-nano' });
  const view = await show();
  Object.assign(transcriptModelConfig, stored);
  expect(models(view).props.value).toBe('cohere:transcribe-2-nano');
  expect(await started(view)).toMatchObject({ provider: 'cohere', model: 'transcribe-2-nano', language: null });
});

test('Cohere is told only a language that it knows', async () => {
  cohere = [nano];
  const view = await show();
  await choose(view, 'cohere:transcribe-2-nano');
  const row = () => view.root.findByType(LanguageRow).props;
  await act(async () => { row().onChange('de'); });
  expect(row().value).toBe('de');
  await act(async () => { row().onChange('ru'); });
  expect(row().value).toBe('auto');
  expect(text(view)).toContain('This model knows only the languages of the list, not Russian.');
});

test('the next time the dialog has the model of the settings again', async () => {
  withKey = ['deepgram'];
  const view = await show();
  const dialog = (open: boolean) => <RetranscribeDialog open={open} onOpenChange={() => {}} meetingId="m" meetingFolderPath="/meetings/m" />;
  await choose(view, 'company:deepgram/nova-3');
  await act(async () => { view.update(dialog(false)); });
  await act(async () => { view.update(dialog(true)); });
  expect(models(view).props.value).toBe('parakeet:v3');
  expect(text(view)).not.toContain('Deepgram');
});
