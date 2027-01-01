import React from 'react';
import { afterAll, afterEach, beforeEach, expect, jest, mock, test } from 'bun:test';
import { act, create, type ReactTestInstance, type ReactTestRenderer } from 'react-test-renderer';

// The window as a whole: the sidebar, the page and what lies over them. The light, the veil and who decides about them are real
const Nothing = () => null;
const Through = ({ children }: any) => children;
const { RecordingStatus } = { ...await import('../../src/contexts/RecordingStateContext') };
const { IDLE, RECORDING, STOPPING } = RecordingStatus;
let recording: { status: string; isRecording: boolean; isPaused: boolean };
const handlers = new Map<string, (event: { payload: unknown }) => void>();
/** A setting */
let canImport = true;
const showMessage = mock((_title: string) => {});
const contexts = '../../src/contexts';
const parts = '../../src/components';
/** Only the named export, and it does nothing */
const without = (path: string, name: string) => ({ [path]: () => ({ [name]: Nothing }) });
const around = (path: string, name: string, rest: object = {}) => ({ [path]: () => ({ [name]: Through, ...rest }) });
const fakes: Record<string, () => Record<string, unknown>> = {
  '@tauri-apps/api/core': () => ({ invoke: async (command: string) => (command === 'get_onboarding_status' ? { completed: true } : null) }),
  '@tauri-apps/api/event': () => ({ listen: async (name: string, handler: (event: { payload: unknown }) => void) => {
    handlers.set(name, handler);
    return () => {};
  } }),
  'next/navigation': () => ({ usePathname: () => '/' }),
  'next/link': () => ({ default: ({ children, ...props }: any) => <a {...props}>{children}</a> }),
  sonner: () => ({ Toaster: Nothing, toast: { error: showMessage, info: showMessage } }),
  '../../src/types/betaFeatures': () => ({ loadBetaFeatures: () => ({ importAndRetranscribe: canImport }) }),
  '../../src/lib/theme': () => ({ useTheme: () => 'dark', followTheme() {} }),
  ...around(`${contexts}/RecordingStateContext`, 'RecordingStateProvider', { useRecordingState: () => recording }),
  ...around(`${contexts}/TranscriptContext`, 'TranscriptProvider'),
  ...around(`${contexts}/ConfigContext`, 'ConfigProvider', { useConfig: () => ({ betaFeatures: { importAndRetranscribe: true } }) }),
  ...around(`${contexts}/OllamaDownloadContext`, 'OllamaDownloadProvider'),
  ...around(`${contexts}/OnboardingContext`, 'OnboardingProvider'),
  ...around(`${parts}/Sidebar/SidebarProvider`, 'SidebarProvider', { useSidebar: () => ({}) }),
  ...around(`${contexts}/SpeakerQueueContext`, 'SpeakerQueueProvider'),
  ...around(`${contexts}/RecordingPostProcessingProvider`, 'RecordingPostProcessingProvider'),
  ...around(`${contexts}/RecordingWindowContext`, 'RecordingWindowProvider'),
  ...around(`${contexts}/DictationContext`, 'DictationProvider', { useDictation: () => ({ overview: null }) }),
  ...without(`${parts}/Logo`, 'default'),
  ...without(`${parts}/shared/DownloadProgressToast`, 'DownloadProgressToastProvider'),
  ...without(`${parts}/RecordingAnnouncer`, 'RecordingAnnouncer'),
  ...without(`${parts}/RecordingPhaseReporter`, 'RecordingPhaseReporter'),
  ...without(`${parts}/RecordingInFront`, 'RecordingInFront'),
  ...without(`${parts}/RecordingRequestListener`, 'RecordingRequestListener'),
  ...without(`${parts}/DamagedSettings`, 'DamagedSettings'),
  ...without(`${parts}/DataPlaceNotice`, 'DataPlaceNotice'),
  ...without(`${parts}/Dictation/ClaudeChanges`, 'ClaudeChangesNotice'),
  ...without(`${parts}/LinkQuestion`, 'LinkQuestion'),
  ...without(`${parts}/SharedShortcuts`, 'SharedShortcuts'),
  ...without(`${parts}/onboarding`, 'OnboardingFlow'),
  [`${parts}/MeetingLight/MeetingLight`]: () => ({ MeetingLight: ({ mood }: any) => <canvas data-mood={mood} /> }),
  '../../src/lib/recordingLevels': () => ({ watchLevels: () => () => {} }),
  [`${parts}/Settings/SettingsDialog`]: () => ({ SettingsDialog: () => <i data-over="settings" data-open={useSettings().section !== null} /> }),
  [`${parts}/ImportAudio`]: () => ({
    ImportDropOverlay: ({ visible }: any) => <i data-over="drop" data-open={visible} />,
    ImportAudioDialog: ({ open, preselectedFile }: any) => <i data-over="import" data-open={open} data-file={preselectedFile?.path} />,
  }),
};
const originals = await Promise.all(Object.keys(fakes).map(async (path) => [path, { ...await import(path) }] as const));
for (const [path, exports] of originals) mock.module(path, () => ({ ...exports, ...fakes[path]() }));
afterAll(() => { for (const [path, exports] of originals) mock.module(path, () => exports); });
const { useSettings } = await import('../../src/contexts/SettingsContext');
const { default: RootLayout } = await import('../../src/app/layout');

const globals = ['window', 'document'].map((name) => [name, Object.getOwnPropertyDescriptor(globalThis, name)] as const);
let view: ReactTestRenderer;
const become = (next: Partial<typeof recording>) => act(async () => {
  recording = { ...recording, ...next };
  view.update(<RootLayout><article /></RootLayout>);
});
const tell = (name: string, payload: unknown = null) => act(async () => { handlers.get(name)!({ payload }); });
const classes = (element: ReactTestInstance) => String(element.props.className).split(' ');
const page = () => view.root.findByType('article').parent!;
const sidebar = () => classes(view.root.findByType('aside'));
const over = (name: string) => view.root.findByProps({ 'data-over': name });
const isInPage = (element: ReactTestInstance | null): boolean => element !== null && (element.type === 'main' || isInPage(element.parent));

beforeEach(async () => {
  jest.useFakeTimers();
  handlers.clear();
  recording = { status: IDLE, isRecording: false, isPaused: false };
  const seen = Object.assign(new EventTarget(), { visibilityState: 'visible' });
  const values = { document: seen, window: Object.assign(new EventTarget(), { matchMedia: () => ({ matches: false }) }) };
  for (const [name, value] of Object.entries(values)) Object.defineProperty(globalThis, name, { configurable: true, writable: true, value });
  await act(async () => { view = create(<RootLayout><article /></RootLayout>); });
});
afterEach(async () => {
  await act(async () => { view.unmount(); });
  jest.useRealTimers();
  for (const [name, original] of globals) {
    if (original) Object.defineProperty(globalThis, name, original);
    else Reflect.deleteProperty(globalThis, name);
  }
});

test('the sidebar goes with the recording and comes back with the text', async () => {
  expect(sidebar()).not.toContain('hidden');
  await become({ status: RECORDING, isRecording: true });
  expect(sidebar()).toContain('hidden');
  await become({ status: STOPPING });
  expect(sidebar()).toContain('hidden');
  expect(page().props.inert).toBe('true');
  const show = view.root.findAll(({ type, children }) => type === 'button' && children.includes('Show the text'))[0];
  await act(async () => { show.props.onClick(); });
  expect(sidebar()).not.toContain('hidden');
  expect(page().props.inert).toBeUndefined();
  expect(view.root.findByType('canvas').props['data-mood']).toBe('strip');
});

test('the settings and the import of a file open over the veil', async () => {
  await become({ status: RECORDING, isRecording: true });
  await become({ status: STOPPING });
  expect(page().props.inert).toBe('true');
  await tell('open-settings');
  await tell('tauri://drag-enter', { paths: ['/talk.m4a'] });
  expect(['settings', 'drop'].map((name) => over(name).props['data-open'])).toEqual([true, true]);
  await tell('tauri://drag-drop', { paths: ['/talk.m4a'] });
  expect(over('import').props).toMatchObject({ 'data-open': true, 'data-file': '/talk.m4a' });
  // What is hidden with the page could not be used
  expect(['settings', 'drop', 'import'].map((name) => isInPage(over(name)))).toEqual([false, false, false]);
  expect(page().props.inert).toBe('true');
});

test('a drag without files is none of its business: of selected text, of a link, or of its own meeting', async () => {
  const drags = [{ paths: [] }, {}, { paths: ['https://example.com/talk.mp3'] }, { paths: ['/T/tandem-drag/meeting-1/Weekly.md'] }];
  for (const isOn of [true, false]) {
    canImport = isOn;
    for (const drag of drags) {
      await tell('tauri://drag-enter', { ...drag, position: { x: 9, y: 9 } });
      expect(over('drop').props['data-open']).toBe(false);
      await tell('tauri://drag-drop', { ...drag, position: { x: 9, y: 9 } });
      expect(over('import').props['data-open']).toBe(false);
    }
  }
  canImport = true;
  expect(showMessage).not.toHaveBeenCalled();
  await tell('tauri://drag-drop', { paths: ['/letter.txt'] });
  expect(showMessage.mock.calls.map(([title]) => title)).toEqual(['This cannot be imported']);
});
