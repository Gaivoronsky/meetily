import React from 'react';
import { afterAll, beforeEach, describe, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const originals = await Promise.all([
  '@tauri-apps/api/core', '@tauri-apps/api/event', '@tauri-apps/plugin-store', '../../src/contexts/ConfigContext',
  '../../src/contexts/RecordingStateContext', '../../src/components/DeviceSelection',
  '../../src/components/CallSettings', '../../src/components/CalendarSettings', 'sonner', '../../src/components/ConfirmationModel/confirmation-modal',
].map(async (path) => [path, { ...await import(path) }] as const));
// The lists clear their timers when another section opens
const originalWindow = Object.getOwnPropertyDescriptor(globalThis, 'window');
Object.defineProperty(globalThis, 'window', { configurable: true, value: { setTimeout, clearTimeout } });
afterAll(() => {
  for (const [path, exports] of originals) mock.module(path, () => exports);
  if (originalWindow) Object.defineProperty(globalThis, 'window', originalWindow); else Reflect.deleteProperty(globalThis, 'window');
});

let stored: Record<string, unknown>;
let failToSave: boolean;
let failToLoad = false;
let companyAfterRecording: string | null = null;
/** Saving waits for this */
let disk: Promise<void> = Promise.resolve();
/** The next answer about what is stored waits for this */
let reading: Promise<void> | null = null;
const invoke = mock(async (command: string, args?: { preferences: Record<string, unknown> }): Promise<unknown> => {
  if (command === 'get_recording_preferences') {
    if (failToLoad) throw 'Store is unavailable';
    const answer = structuredClone(stored);
    const wait = reading;
    reading = null;
    await wait;
    return answer;
  }
  if (command === 'set_recording_preferences') {
    await disk;
    if (failToSave) throw 'Disk is full';
    stored = args!.preferences;
  }
  if (command === 'get_voices') return voices;
  if (command === 'delete_all_voices') {
    if (failToDelete) throw 'The voices could not be deleted.';
    voices = [];
    // As in Rust, before the answer
    events.get('voices-changed')!();
  }
  return null;
});
/** The samples of all people */
let voices: object[] = [];
let failToDelete = false;
const setSelectedDevices = mock((_devices: unknown) => {});
const showError = mock((_title: string, _options?: unknown) => {});
const showSuccess = mock((_title: string) => {});
/** What the page asks before it deletes */
let question: { isOpen: boolean; title?: string; text: string; onConfirm: () => void; onCancel: () => void };
const DeviceSelection = (_props: { onDeviceChange: (devices: unknown) => void }) => null;
const events = new Map<string, () => void>();
mock.module('@tauri-apps/api/core', () => ({ invoke }));
mock.module('@tauri-apps/api/event', () => ({
  listen: async (name: string, handler: () => void) => {
    events.set(name, handler);
    return () => { events.delete(name); };
  },
}));
mock.module('@tauri-apps/plugin-store', () => ({ Store: { load: async () => ({ get: async () => true }) } }));
mock.module('../../src/contexts/ConfigContext', () => ({
  useConfig: () => ({ setSelectedDevices, identifySpeakersAfterRecording: true, setIdentifySpeakersAfterRecording: () => {}, companyAfterRecording }),
}));
mock.module('../../src/contexts/RecordingStateContext', () => ({ useRecordingState: () => ({ isRecording: false }) }));
mock.module('../../src/components/DeviceSelection', () => ({ DeviceSelection }));
mock.module('../../src/components/CallSettings', () => ({ CallSettings: () => null }));
mock.module('../../src/components/CalendarSettings', () => ({ CalendarSettings: () => null }));
mock.module('sonner', () => ({ toast: { error: showError, success: showSuccess } }));
mock.module('../../src/components/ConfirmationModel/confirmation-modal', () => ({ ConfirmationModal: (props: typeof question) => { question = props; return null; } }));
const { RecordingSettings } = await import('../../src/components/RecordingSettings');
const { RecordingDevices } = await import('../../src/components/Settings/RecordingDevices');

let view: ReactTestRenderer;
const checked = (id: string) => view.root.findByProps({ id, role: 'switch' }).props['aria-checked'];
const chooseDevices = (micDevice: string | null) => act(async () => { view.root.findByType(DeviceSelection).props.onDeviceChange({ micDevice, systemDevice: null }); });
/** Another section opens instead of this one */
const open = async (section: React.ReactElement) => {
  await act(async () => { view.unmount(); });
  await act(async () => { view = create(section); });
};
const saveAudio = (enabled: boolean) => act(async () => { view.root.findByProps({ id: 'save-audio' }).props.onCheckedChange(enabled); });
beforeEach(async () => {
  stored = {
    save_folder: '/rec', auto_save: true, file_format: 'mp4', device_selection_version: [0, 0],
    preferred_mic_device: 'USB Mic', preferred_system_device: null, system_audio_backend: 'coreaudio',
  };
  [failToSave, failToDelete, voices] = [false, false, []];
  setSelectedDevices.mockClear();
  showError.mockClear();
  showSuccess.mockClear();
  await act(async () => { view = create(<RecordingSettings />); });
});

test('without saved audio there are no speakers, and the other preferences stay', async () => {
  expect(checked('identify-speakers')).toBe(true);
  await saveAudio(false);
  expect(stored).toMatchObject({ auto_save: false, preferred_mic_device: 'USB Mic', system_audio_backend: 'coreaudio' });
  expect(checked('identify-speakers')).toBe(false);
  expect(JSON.stringify(view.toJSON())).not.toContain('/rec');
});

test('it is not said that all runs on this device if a company writes the words', async () => {
  const about = () => JSON.stringify(view.root.findByProps({ id: 'identify-speakers-about' }).props.children);
  expect(about()).toContain('Runs on this device');
  companyAfterRecording = 'deepgram/nova-3';
  await act(async () => { view = create(<RecordingSettings />); });
  companyAfterRecording = null;
  expect(about()).not.toContain('Runs on this device');
  expect(about()).toContain('the company below writes the words');
});

test('the folder for recordings can be changed, and the choice is not set back by another switch', async () => {
  await act(async () => { view.root.findByProps({ 'aria-label': 'Change: Recordings folder' }).props.onClick(); });
  expect(invoke).toHaveBeenLastCalledWith('select_recording_folder');
  // As Rust does after the choice
  stored = { ...stored, save_folder: '/other' };
  await act(async () => { events.get('recording-preferences-changed')!(); });
  expect(JSON.stringify(view.toJSON())).toContain('/other');
  await saveAudio(false);
  expect(stored).toMatchObject({ save_folder: '/other', auto_save: false });
});

test('the others are told apart only if the user wants it, also with settings of an older version', async () => {
  expect(stored).not.toHaveProperty('tell_others_apart');
  expect(checked('tell-others-apart')).toBe(false);
  await act(async () => { view.root.findByProps({ id: 'tell-others-apart' }).props.onCheckedChange(true); });
  expect(stored).toMatchObject({ tell_others_apart: true, preferred_mic_device: 'USB Mic' });
  expect(checked('tell-others-apart')).toBe(true);
});

test('people are recognized until the user switches it off, and no other setting brings it back', async () => {
  // Settings of an older version
  expect(stored).not.toHaveProperty('recognize_people');
  expect(checked('recognize-people')).toBe(true);
  expect(JSON.stringify(view.root.findByProps({ id: 'recognize-people-about' }).props.children)).toBe('"Whenever the speakers of a meeting are identified. Only people whose voice you have saved."');
  await act(async () => { view.root.findByProps({ id: 'recognize-people' }).props.onCheckedChange(false); });
  expect(checked('recognize-people')).toBe(false);
  await saveAudio(false);
  await open(<RecordingDevices />);
  await chooseDevices('AirPods');
  expect(stored).toMatchObject({ recognize_people: false, auto_save: false, preferred_mic_device: 'AirPods' });
  await open(<RecordingSettings />);
  expect(checked('recognize-people')).toBe(false);
});

describe('Delete all voices', () => {
  const rows = () => view.root.findAll(({ type, props }) => type === 'button' && props['aria-label'] === 'Delete all voices');
  const ask = () => act(async () => { rows()[0].props.onClick(); });
  const samples = [{ id: 'a' }, { id: 'b' }];

  test('is there only if there are some, also if that changes while the settings are open', async () => {
    expect(rows()).toHaveLength(0);
    voices = samples;
    await act(async () => { events.get('voices-changed')!(); });
    expect(rows()).toHaveLength(1);
    voices = [];
    await act(async () => { events.get('voices-changed')!(); });
    expect(rows()).toHaveLength(0);
  });

  test('asks first, says that it is done, and goes', async () => {
    voices = samples;
    await open(<RecordingSettings />);
    expect(question.isOpen).toBe(false);
    await ask();
    expect(question).toMatchObject({ isOpen: true, title: 'Delete all voices?', text: 'People and names stay. Copies of the data, for example of Time Machine, keep the voices.' });
    await act(async () => { question.onCancel(); });
    expect(question.isOpen).toBe(false);
    expect(invoke.mock.calls.filter(([command]) => command === 'delete_all_voices')).toHaveLength(0);
    await ask();
    // Two clicks are one answer
    await act(async () => { question.onConfirm(); question.onConfirm(); });
    expect(invoke.mock.calls.filter(([command]) => command === 'delete_all_voices')).toHaveLength(1);
    expect([question.isOpen, rows().length]).toEqual([false, 0]);
    expect(showSuccess.mock.calls).toEqual([['All voices are deleted']]);
  });

  test('is there also if the settings of the recording cannot be loaded', async () => {
    [voices, failToLoad] = [samples, true];
    await open(<RecordingSettings />);
    failToLoad = false;
    expect(view.root.findAllByProps({ id: 'recognize-people' })).toHaveLength(0);
    await ask();
    await act(async () => { question.onConfirm(); });
    expect([rows().length, voices]).toEqual([0, []]);
  });

  test('does not ask again by itself with the next voice', async () => {
    voices = samples;
    await open(<RecordingSettings />);
    await ask();
    for (const next of [[], samples]) {
      voices = next;
      await act(async () => { events.get('voices-changed')!(); });
      expect(question.isOpen).toBe(false);
    }
    expect(rows()).toHaveLength(1);
  });

  test('keeps the question if it did not work', async () => {
    [voices, failToDelete] = [samples, true];
    await open(<RecordingSettings />);
    await ask();
    await act(async () => { question.onConfirm(); });
    expect(showError.mock.calls).toEqual([['The voices could not be deleted', {}]]);
    expect([question.isOpen, rows().length]).toEqual([true, 1]);
    failToDelete = false;
    await act(async () => { question.onConfirm(); });
    expect([question.isOpen, rows().length]).toEqual([false, 0]);
  });
});

test('a new microphone is used by the next recording', async () => {
  await open(<RecordingDevices />);
  await chooseDevices('AirPods');
  expect(stored).toMatchObject({ preferred_mic_device: 'AirPods', device_selection_version: [1, 0] });
  expect(setSelectedDevices).toHaveBeenLastCalledWith({ micDevice: 'AirPods', systemDevice: null });
});

test('after a failure the controls show what is stored', async () => {
  failToSave = true;
  await saveAudio(false);
  expect(checked('save-audio')).toBe(true);
  await open(<RecordingDevices />);
  await chooseDevices('AirPods');
  expect(setSelectedDevices).toHaveBeenLastCalledWith({ micDevice: 'USB Mic', systemDevice: null });
  expect(view.root.findByType(DeviceSelection).props).toMatchObject({ selectedDevices: { micDevice: 'USB Mic' } });
  expect(showError).toHaveBeenCalledTimes(2);
});

/** The first saving waits for the returned function */
const slowDisk = () => {
  let finish = () => {};
  disk = new Promise((resolve) => { finish = resolve; });
  return () => act(async () => { finish(); });
};

test('choices made while another one is being saved are all kept', async () => {
  const finish = slowDisk();
  await saveAudio(false);
  // Not disabled, or it would lose the keyboard focus
  expect(view.root.findByProps({ id: 'save-audio', role: 'switch' }).props.disabled).toBeFalsy();
  await act(async () => { view.root.findByProps({ id: 'tell-others-apart' }).props.onCheckedChange(true); });
  await finish();
  expect(stored).toMatchObject({ auto_save: false, tell_others_apart: true });
  expect([checked('save-audio'), checked('tell-others-apart')]).toEqual([false, true]);
});

test('an answer from before a choice does not bring the old value back', async () => {
  let answer = () => {};
  reading = new Promise((resolve) => { answer = resolve; });
  await act(async () => { events.get('recording-preferences-changed')!(); });
  await saveAudio(false);
  await act(async () => { answer(); });
  expect(checked('save-audio')).toBe(false);
  await act(async () => { view.root.findByProps({ id: 'tell-others-apart' }).props.onCheckedChange(true); });
  expect(stored).toMatchObject({ auto_save: false, tell_others_apart: true });
});

test('microphones chosen one after another do not come back', async () => {
  await open(<RecordingDevices />);
  const finish = slowDisk();
  await chooseDevices('Headset');
  await chooseDevices('AirPods');
  await finish();
  expect(stored).toMatchObject({ preferred_mic_device: 'AirPods' });
  // The answer to the first choice does not bring its microphone back
  expect(setSelectedDevices.mock.calls.map(([devices]) => (devices as { micDevice: string }).micDevice)).toEqual(['Headset', 'AirPods', 'AirPods']);
});

test('the next section waits for a choice that is still being saved, and keeps it', async () => {
  const finish = slowDisk();
  await saveAudio(false);
  await open(<RecordingDevices />);
  expect(view.root.findAllByType(DeviceSelection)).toHaveLength(0);
  await finish();
  await chooseDevices('AirPods');
  expect(stored).toMatchObject({ auto_save: false, preferred_mic_device: 'AirPods' });
});

test('preferences that could not be loaded are not shown as defaults and can be loaded again', async () => {
  failToLoad = true;
  await act(async () => { view = create(<RecordingSettings />); });
  expect(JSON.stringify(view.toJSON())).toContain('Store is unavailable');
  expect(view.root.findAllByProps({ id: 'save-audio' })).toHaveLength(0);
  await open(<RecordingDevices />);
  expect(JSON.stringify(view.toJSON())).toContain('Store is unavailable');
  expect(view.root.findAllByType(DeviceSelection)).toHaveLength(0);
  await open(<RecordingSettings />);

  failToLoad = false;
  const retry = view.root.findAll((node) => node.type === 'button' && node.props.children === 'Try again')[0];
  await act(async () => { retry.props.onClick(); });
  expect(checked('save-audio')).toBe(true);
  expect(JSON.stringify(view.toJSON())).not.toContain('Store is unavailable');
});

test('a microphone chosen in the menu bar is not set back by another switch', async () => {
  stored = { ...stored, preferred_mic_device: 'AirPods' };
  await act(async () => { events.get('recording-preferences-changed')!(); });
  await saveAudio(false);
  expect(stored).toMatchObject({ preferred_mic_device: 'AirPods', auto_save: false });
});
