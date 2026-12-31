import React from 'react';
import { afterAll, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestInstance, type ReactTestRenderer } from 'react-test-renderer';

const modules = ['@tauri-apps/api/core', '@tauri-apps/api/event', 'sonner', '../../src/contexts/ConfigContext', '../../src/contexts/SpeakerQueueContext'];
const originals = await Promise.all(modules.map(async (name) => ({ ...await import(name) })));
afterAll(() => { modules.forEach((name, index) => mock.module(name, () => originals[index])); });

let hasModels: boolean;
let withKey: string[];
let choice: string | null;
let finishDownload: (error?: string) => void;
const invoke = mock(async (command: string, _args?: Record<string, unknown>): Promise<unknown> => {
  if (command === 'has_speaker_models') return hasModels;
  if (command === 'download_speaker_models') return new Promise<void>((resolve, reject) => { finishDownload = (error) => (error ? reject(error) : resolve()); });
  if (command === 'get_voice_models') {
    return { models: [{ id: 'deepgram/nova-3', company: 'Deepgram', name: 'Nova-3' }, { id: 'groq/whisper-large-v3', company: 'Groq', name: 'Whisper v3' }], with_key: withKey };
  }
  return null;
});
const events = new Map<string, (event: { payload: unknown }) => void>();
const setCompanyAfterRecording = mock((_model: string | null) => {});
const showError = mock((_title: string, _options?: { description?: string }) => {});
const showSuccess = mock((_title: string, _options?: { description?: string }) => {});
mock.module(modules[0], () => ({ ...originals[0], invoke }));
mock.module(modules[1], () => ({ ...originals[1], listen: async (name: string, listener: (event: { payload: unknown }) => void) => { events.set(name, listener); return () => {}; } }));
mock.module(modules[2], () => ({ ...originals[2], toast: { error: showError, success: showSuccess } }));
mock.module(modules[3], () => ({ ...originals[3], useConfig: () => ({ companyAfterRecording: choice, setCompanyAfterRecording }) }));
let job: { running: boolean; percent: number; company?: string; isSent?: boolean; isRecognizing?: boolean; onlyText?: boolean };
const queue = { skip: mock((_id: string) => {}), refuseCompany: mock((_id: string) => {}) };
const { backend, notifyFinished } = originals[4] as typeof import('../../src/contexts/SpeakerQueueContext');
mock.module(modules[4], () => ({ ...originals[4], useSpeakerJob: () => job, useSpeakerQueue: () => queue }));
const { Select, SelectItem } = await import('../../src/components/ui/select');
const { LiveSpeakersRow } = await import('../../src/components/Settings/LiveSpeakersRow');
const { MeetingWriterRow } = await import('../../src/components/Settings/MeetingWriterRow');
const { SpeakerProgress } = await import('../../src/components/MeetingDetails/SpeakerProgress');

let view: ReactTestRenderer;
const show = (element: React.ReactElement) => act(async () => { view = create(element); });
const text = () => JSON.stringify(view.toJSON());
const words = (node: ReactTestInstance | string): string => (typeof node === 'string' ? node : node.children.map(words).join(''));
const button = (name: string) => view.root.findAll((node) => node.type === 'button' && words(node).includes(name))[0];
/** The closed list is not drawn, so its choices are read from what it was given */
function choices(node: React.ReactNode): string[] {
  return React.Children.toArray(node).flatMap((child) => {
    if (!React.isValidElement<{ value?: string; children?: React.ReactNode }>(child)) return [];
    return child.type === SelectItem ? [child.props.value!] : choices(child.props.children);
  });
}
const list = () => view.root.findByType(Select).props;

beforeEach(() => {
  [hasModels, withKey, choice] = [false, ['deepgram'], null];
  for (const called of [invoke, setCompanyAfterRecording, showError, showSuccess, queue.skip, queue.refuseCompany]) called.mockClear();
});

test('the models for the voices come only with the button', async () => {
  const onChange = mock((_isOn: boolean) => {});
  await show(<LiveSpeakersRow isOn={false} onChange={onChange} />);
  expect(text()).toContain('36 MB');
  expect(button('Download')).toBeUndefined();
  await act(async () => { view.root.findByProps({ id: 'tell-others-apart' }).props.onCheckedChange(true); });
  expect(onChange).toHaveBeenLastCalledWith(true);

  await show(<LiveSpeakersRow isOn onChange={onChange} />);
  expect(text()).toContain('not on this device yet');
  expect(invoke.mock.calls.some(([command]) => command === 'download_speaker_models')).toBe(false);
  await act(async () => { button('Download').props.onClick(); });
  await act(async () => { events.get('speaker-models-progress')!({ payload: 45 }); });
  expect(text()).toContain('45');
  await act(async () => { finishDownload('No network'); });
  expect(showError.mock.calls[0][1]!.description).toContain('No network');
  await act(async () => { button('Download').props.onClick(); });
  await act(async () => { finishDownload(); });
  expect(button('Download')).toBeUndefined();
  expect(text()).not.toContain('not on this device yet');
});

test('a company writes meetings only if the user has a key there and chooses it', async () => {
  await show(<MeetingWriterRow savesSound />);
  expect(list().value).toBe('here');
  expect(choices(list().children)).toEqual(['here', 'deepgram/nova-3']);
  await act(async () => { list().onValueChange('deepgram/nova-3'); });
  expect(setCompanyAfterRecording).toHaveBeenLastCalledWith('deepgram/nova-3');
  await act(async () => { list().onValueChange('here'); });
  expect(setCompanyAfterRecording).toHaveBeenLastCalledWith(null);
});

test('the choice says who gets what, and what it costs', async () => {
  choice = 'deepgram/nova-3';
  await show(<MeetingWriterRow savesSound />);
  for (const part of ['sound of everybody in every meeting is sent to Deepgram', 'your key there pays']) expect(text()).toContain(part);
  expect(text()).not.toContain('There is no key');
  withKey = [];
  await show(<MeetingWriterRow savesSound />);
  expect(text()).toContain('There is no key for Deepgram now, so nothing is sent');
  expect(choices(list().children)).toEqual(['here', 'deepgram/nova-3']);
  await show(<MeetingWriterRow savesSound={false} />);
  expect(list()).toMatchObject({ value: 'here', disabled: true });
});

test('the page of the meeting says who gets the sound, and lets the user refuse', async () => {
  job = { running: false, percent: 0, company: 'Deepgram', isSent: false };
  await show(<SpeakerProgress meetingId="m" />);
  expect(text()).toContain('will be sent to Deepgram');
  await act(async () => { button('Do not send').props.onClick(); });
  expect(queue.refuseCompany).toHaveBeenLastCalledWith('m');
  job = { running: true, percent: 50, company: 'Deepgram', isSent: true };
  await show(<SpeakerProgress meetingId="m" />);
  expect(text()).toContain('Deepgram writes the transcript');
  await act(async () => { button('Cancel').props.onClick(); });
  expect(queue.refuseCompany).toHaveBeenCalledTimes(2);

  // The company has nothing to do with it any more
  job = { running: true, percent: 80, company: 'Deepgram', isSent: true, isRecognizing: true };
  await show(<SpeakerProgress meetingId="m" />);
  expect(text()).toContain('Recognizing people...');
  expect(text()).not.toContain('Deepgram');
  expect(button('Cancel').props.title).toBe('Drop the new transcript and keep the text of the recording');
  job = { running: true, percent: 80, isRecognizing: true };
  await show(<SpeakerProgress meetingId="m" />);
  expect(button('Skip').props.title).toBe('Drop the new transcript and keep the current transcript');
  job = { running: true, percent: 50 };
  await show(<SpeakerProgress meetingId="m" />);
  expect(button('Skip').props.title).toBe('Keep the current transcript');

  job = { running: false, percent: 0 };
  await show(<SpeakerProgress meetingId="m" />);
  expect(text()).toContain('Waiting to identify speakers');
  await act(async () => { button('Skip').props.onClick(); });
  expect(queue.skip).toHaveBeenCalledTimes(1);
  job = { running: true, percent: 30, onlyText: true };
  await show(<SpeakerProgress meetingId="m" />);
  expect(text()).toContain('Writing the text once more');
});

test('the text of the recording stays if the company fails', async () => {
  const local = { meetingId: 'm', title: 'Weekly', folderPath: '/m', provider: 'parakeet' as const, model: 'v3', language: null };
  const company = { model: 'deepgram/nova-3', language: 'ru', withSpeakers: false };
  await backend.start({ ...local, company });
  expect(invoke.mock.calls.at(-1)).toEqual(['start_retranscription_command', expect.objectContaining({
    companyModel: 'deepgram/nova-3', companyOrNothing: true, identifySpeakers: false, language: 'ru',
  })]);
  await backend.start(local);
  expect(invoke.mock.calls.at(-1)![1]).toMatchObject({ companyModel: null, identifySpeakers: true, language: null, afterRecording: 0 });

  notifyFinished({ ...local, company }, 'Deepgram was not reached.');
  expect(showError.mock.calls[0]).toEqual(['Deepgram has not written the transcript', expect.objectContaining({ description: 'Weekly: Deepgram was not reached. The text of the recording stays.' })]);
  notifyFinished({ ...local, company: { ...company, withSpeakers: true } }, 'Deepgram was not reached.');
  expect(showError.mock.calls[1][1]!.description).toContain('The speakers are identified on this computer.');
  notifyFinished({ ...local, company }, 'No speech detected in audio file');
  expect(showError.mock.calls[2][1]!.description).toBe('Weekly: No speech detected in audio file. The text of the recording stays.');
  notifyFinished({ ...local, company }, null);
  expect(showSuccess.mock.calls[0][0]).toBe('Deepgram has written the transcript');
});

test('the text that is written once more sends nothing, and says nothing', async () => {
  const again = { meetingId: 'm', title: 'Weekly', folderPath: '/m', provider: 'tinyasr' as const, model: 'en-ru-uk', language: null, onlyText: { from: 90 } };
  await backend.start(again);
  expect(invoke.mock.calls.at(-1)![1]).toMatchObject({ companyModel: null, identifySpeakers: false, afterRecording: 90 });
  notifyFinished(again, null);
  notifyFinished(again, 'Something has failed');
  // A recording in which nobody speaks is no failure for the speakers either
  notifyFinished({ ...again, onlyText: undefined }, 'No speech detected in audio file');
  expect(showSuccess).not.toHaveBeenCalled();
  expect(showError).not.toHaveBeenCalled();
  // Whether it is a sentence or not
  for (const error of ['The sound of this meeting is still in parts.', 'The sound of this meeting is still in parts']) {
    notifyFinished({ ...again, onlyText: undefined }, error);
    expect(showError.mock.calls.at(-1)![1]!.description).toBe('Weekly: The sound of this meeting is still in parts. The transcript was not changed.');
  }
});
