import React from 'react';
import { afterAll, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const originals = await Promise.all([
  '@tauri-apps/api/core', '@tauri-apps/api/event', '@tauri-apps/plugin-store', '../../src/contexts/ConfigContext',
  '../../src/contexts/RecordingStateContext', '../../src/lib/analytics', '../../src/components/DeviceSelection',
  '../../src/components/CallSettings', '../../src/components/CalendarSettings', '../../src/components/RecordingWindowSettings', '../../src/components/AudioBackendSelector', '../../src/hooks/usePlatform', 'sonner',
].map(async (path) => [path, { ...await import(path) }] as const));
afterAll(() => { for (const [path, exports] of originals) mock.module(path, () => exports); });

let stored: Record<string, unknown>;
let failToSave: boolean;
let failToLoad = false;
/** Saving waits for this */
let disk: Promise<void> = Promise.resolve();
const invoke = mock(async (command: string, args?: { preferences: Record<string, unknown> }): Promise<unknown> => {
  if (command === 'get_recording_preferences') {
    if (failToLoad) throw 'Store is unavailable';
    return structuredClone(stored);
  }
  if (command === 'set_recording_preferences') {
    await disk;
    if (failToSave) throw 'Disk is full';
    stored = args!.preferences;
  }
  return null;
});
const setSelectedDevices = mock((_devices: unknown) => {});
const showError = mock((_title: string, _options?: unknown) => {});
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
  useConfig: () => ({ setSelectedDevices, identifySpeakersAfterRecording: true, setIdentifySpeakersAfterRecording: () => {} }),
}));
mock.module('../../src/contexts/RecordingStateContext', () => ({ useRecordingState: () => ({ isRecording: false }) }));
mock.module('../../src/lib/analytics', () => ({ default: { track: async () => {} } }));
mock.module('../../src/components/DeviceSelection', () => ({ DeviceSelection }));
mock.module('../../src/components/CallSettings', () => ({ CallSettings: () => null }));
mock.module('../../src/components/CalendarSettings', () => ({ CalendarSettings: () => null }));
mock.module('../../src/components/RecordingWindowSettings', () => ({ RecordingWindowSettings: () => null }));
mock.module('../../src/components/AudioBackendSelector', () => ({ AudioBackendSelector: () => null }));
let platform = 'macos';
mock.module('../../src/hooks/usePlatform', () => ({ usePlatform: () => platform }));
mock.module('sonner', () => ({ toast: { error: showError } }));
const { RecordingSettings } = await import('../../src/components/RecordingSettings');

let view: ReactTestRenderer;
const checked = (id: string) => view.root.findByProps({ id, role: 'switch' }).props['aria-checked'];
const saveAudio = (enabled: boolean) => act(async () => { view.root.findByProps({ id: 'save-audio' }).props.onCheckedChange(enabled); });
beforeEach(async () => {
  stored = {
    save_folder: '/rec', auto_save: true, file_format: 'mp4', device_selection_version: [0, 0],
    preferred_mic_device: 'USB Mic', preferred_system_device: null, system_audio_backend: 'coreaudio',
  };
  failToSave = false;
  setSelectedDevices.mockClear();
  showError.mockClear();
  await act(async () => { view = create(<RecordingSettings />); });
});

test('without saved audio there are no speakers, and the other preferences stay', async () => {
  expect(checked('identify-speakers')).toBe(true);
  await saveAudio(false);
  expect(stored).toMatchObject({ auto_save: false, preferred_mic_device: 'USB Mic', system_audio_backend: 'coreaudio' });
  expect(checked('identify-speakers')).toBe(false);
  expect(JSON.stringify(view.toJSON())).not.toContain('/rec');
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

test('the screen stays on only if the user wants it, and only macOS can do that', async () => {
  expect(checked('keep-screen-on')).toBe(false);
  await act(async () => { view.root.findByProps({ id: 'keep-screen-on' }).props.onCheckedChange(true); });
  expect(stored).toMatchObject({ keep_screen_on: true, auto_save: true });
  platform = 'linux';
  await act(async () => { view = create(<RecordingSettings />); });
  expect(view.root.findAllByProps({ id: 'keep-screen-on' })).toHaveLength(0);
  platform = 'macos';
});

test('a new microphone is used by the next recording', async () => {
  await act(async () => {
    view.root.findByType(DeviceSelection).props.onDeviceChange({ micDevice: 'AirPods', systemDevice: null });
  });
  expect(stored).toMatchObject({ preferred_mic_device: 'AirPods', device_selection_version: [1, 0] });
  expect(setSelectedDevices).toHaveBeenLastCalledWith({ micDevice: 'AirPods', systemDevice: null });
});

test('after a failure the controls show what is stored', async () => {
  failToSave = true;
  await saveAudio(false);
  expect(checked('save-audio')).toBe(true);
  await act(async () => {
    view.root.findByType(DeviceSelection).props.onDeviceChange({ micDevice: 'AirPods', systemDevice: null });
  });
  expect(setSelectedDevices).toHaveBeenLastCalledWith({ micDevice: 'USB Mic', systemDevice: null });
  expect(showError).toHaveBeenCalledTimes(2);
});

test('choices made while another one is being saved are all kept', async () => {
  let finish = () => {};
  disk = new Promise((resolve) => { finish = resolve; });
  await saveAudio(false);
  // Not disabled, or it would lose the keyboard focus
  expect(view.root.findByProps({ id: 'save-audio', role: 'switch' }).props.disabled).toBeFalsy();
  await act(async () => {
    view.root.findByType(DeviceSelection).props.onDeviceChange({ micDevice: 'AirPods', systemDevice: null });
  });
  await act(async () => { finish(); });
  expect(stored).toMatchObject({ auto_save: false, preferred_mic_device: 'AirPods' });
  expect(checked('save-audio')).toBe(false);
  expect(setSelectedDevices).toHaveBeenLastCalledWith({ micDevice: 'AirPods', systemDevice: null });
  // The answer to the first choice does not bring the old microphone back
  expect(setSelectedDevices).not.toHaveBeenCalledWith({ micDevice: 'USB Mic', systemDevice: null });
});

test('preferences that could not be loaded are not shown as defaults and can be loaded again', async () => {
  failToLoad = true;
  await act(async () => { view = create(<RecordingSettings />); });
  expect(JSON.stringify(view.toJSON())).toContain('Store is unavailable');
  expect(view.root.findAllByProps({ id: 'save-audio' })).toHaveLength(0);
  expect(view.root.findAllByType(DeviceSelection)).toHaveLength(0);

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
