import React from 'react';
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestInstance, type ReactTestRenderer } from 'react-test-renderer';
import { ALL_SECTIONS, type SettingsSection } from '../../src/components/Settings/sections';
import { newMode } from '../../src/lib/dictation';

const paths = [
  '@tauri-apps/api/core', '@tauri-apps/api/event', '@radix-ui/react-dialog', '@tauri-apps/plugin-store', '@tauri-apps/api/app', 'next/navigation',
  '../../src/contexts/ConfigContext', '../../src/contexts/SettingsContext', '../../src/contexts/RecordingStateContext', '../../src/contexts/OllamaDownloadContext',
  '../../src/hooks/usePlatform', '../../src/components/ConfirmationModel/confirmation-modal',
  '../../src/components/ui/dialog', '../../src/components/ui/dropdown-menu', '../../src/components/ui/popover',
];
const originals = await Promise.all(paths.map(async (path) => ({ ...await import(path) })));
const globals = ['window', 'localStorage'].map((name) => [name, Object.getOwnPropertyDescriptor(globalThis, name)] as const);
afterAll(() => {
  paths.forEach((path, index) => mock.module(path, () => originals[index]));
  for (const [name, original] of globals) { if (original) Object.defineProperty(globalThis, name, original); else Reflect.deleteProperty(globalThis, name); }
});
const replace = (path: string, parts: object) => {
  const index = paths.findIndex((each) => each.endsWith(path));
  mock.module(paths[index], () => ({ ...originals[index], ...parts }));
};
const Nothing = () => null;
const Pass = ({ children }: { children?: React.ReactNode }) => <>{children}</>;

/** Everything is switched on, so that every row is there */
let isMac: boolean;
const model = (name: string, more = {}) => ({ name, size_mb: 1, status: 'Available', description: '', ...more });
const agent = { id: 'claude-code', name: 'Claude Code', found: true, connected: true, outdated: false, file: 'settings.json', problem: null };
const SETTINGS = {
  shortcut: 'alt+Space', change_mode: 'alt+shift+KeyK', answer: 'alt+shift+Space', cancel: 'Escape', send: null, push_to_talk: null, toggle_key: null, mouse_button: null, send_key: null,
  effects: 'soft', volume: 0.7, other_sound: 'pause', auto_paste: true, keep_days: null, keep_model_seconds: 300, starred_microphones: [], hidden_microphones: [], starred_models: [],
};
const answers: Record<string, () => unknown> = {
  get_dictation_overview: () => ({ supported: isMac, trusted: true, sees_screen: true, vocabulary: [], modes: { active: 'a', modes: [newMode('voice_to_text', 'a')] }, settings: SETTINGS }),
  get_recording_window_settings: () => ({ supported: isMac, style: 'classic', keep_on_screen: false, live_text: false, shortcut: 'alt+shift+KeyR', template: 'a' }),
  get_recording_preferences: () => ({ save_folder: '/rec', auto_save: true, file_format: 'mp4', device_selection_version: [1, 1], preferred_mic_device: null, preferred_system_device: null }),
  get_call_settings: () => ({ supported: isMac, enabled: true, automatic: false, muted: [], open_at_login: false }),
  get_calendar_settings: () => ({ supported: isMac, denied: false, reminds: true, shows_next: true, names_recordings: true }),
  get_agent_status: () => (isMac ? [agent] : []),
  get_silent_projects: () => [],
  get_notification_settings: () => ({ enabled: false, denied: false }),
  get_claude_access: () => ({ enabled: true, dictations: true, vocabulary: true, replacements: false, has_dictation: isMac, claude_code_command: 'claude mcp add tandem', claude_code_names: [], is_claude_code_lost: false, is_claude_desktop_lost: false }),
  get_audio_backend_info: () => (isMac ? ['a', 'b'].map((id) => ({ id, name: id, description: id })) : []),
  get_command_line_tool: () => [true, '/bin/tandem'],
  get_dictation_script: () => ({ path: null, problem: null }),
  get_updates: () => (isMac ? { version: '1.0.0', looks: false, last_look: null, found: { version: '1.1.0', notes: '' }, is_put_away: true, installed: null } : null),
  get_task_settings: () => ({ finds_tasks: true }),
  get_voices: () => [{ id: 'a', person_id: 'anna', meeting_id: null, seconds: 30 }],
  list_microphones: () => ['Mac'],
  get_audio_devices: () => [],
  get_voice_models: () => ({ models: [], with_key: [], keys: { place: 'keychain', error: null } }),
  api_list_templates: () => [{ id: 'a', name: 'A', description: 'a' }],
  whisper_get_available_models: () => [model('small')],
  parakeet_get_available_models: () => [model('parakeet-tdt-0.6b-v3-int8')],
  tinyasr_get_available_models: () => [model('en', { title: 'English', languages: ['en'] })],
  cohere_get_available_models: () => [model('transcribe-2-nano', { title: 'Cohere Transcribe 2 Nano', languages: ['en'] })],
  builtin_ai_list_models: () => [],
};
replace('api/core', { invoke: async (command: string) => answers[command]?.() ?? null });
replace('api/event', { listen: async () => () => {}, emit: async () => {} });
replace('react-dialog', { Root: Pass, Portal: Pass, Overlay: Nothing, Content: Pass, Title: Pass, Description: Pass, Close: Nothing });
replace('plugin-store', { Store: { load: async () => ({ get: async () => true }) }, load: async () => ({ get: async () => false }) });
replace('api/app', { getVersion: async () => '1' });
replace('navigation', { usePathname: () => '/', useRouter: () => ({ push() {} }) });
const config = {
  storageLocations: null, isLoadingPreferences: false, loadPreferences: async () => {}, selectedDevices: {}, companyAfterRecording: null, identifySpeakersAfterRecording: true,
  transcriptModelConfig: { provider: 'parakeet', model: 'parakeet-tdt-0.6b-v3-int8' }, setTranscriptModelConfig() {}, selectedLanguage: 'auto', apiKeysStatus: null, models: [], providerApiKeys: {},
  modelConfig: { provider: 'claude-code', model: 'opus', whisperModel: 'small' }, isModelConfigSaved: true, isModelsInSidebar: false, isAutoSummary: false, rewritesContinued: false,
  betaFeatures: { importAndRetranscribe: true }, modelOptions: { ollama: [], claude: [], groq: [], openai: [], openrouter: [], 'claude-code': [], 'builtin-ai': [], 'custom-openai': [] },
};
replace('ConfigContext', { useConfig: () => config });
let section: SettingsSection;
const openSettings = mock((_section?: SettingsSection) => {});
replace('SettingsContext', { useSettings: () => ({ section, openSettings, closeSettings: () => {} }) });
replace('RecordingStateContext', { useRecordingState: () => ({ isRecording: false }) });
replace('OllamaDownloadContext', { useOllamaDownload: () => ({ isDownloading: () => false, getProgress: () => undefined, downloadingModels: new Set() }) });
replace('usePlatform', { usePlatform: () => (isMac ? 'macos' : 'linux') });
replace('confirmation-modal', { ConfirmationModal: Nothing });
replace('ui/dialog', { Dialog: Nothing, DialogOverlay: Nothing });
const menu = (names: string[]) => Object.fromEntries(names.map((name) => [name, name.endsWith('Content') ? Nothing : Pass]));
replace('dropdown-menu', menu(Object.keys(originals[13])));
replace('popover', menu(Object.keys(originals[14])));

const { SettingsDialog } = await import('../../src/components/Settings/SettingsDialog');
const { DictationProvider } = await import('../../src/contexts/DictationContext');
const { RecordingWindowProvider } = await import('../../src/contexts/RecordingWindowContext');
const { SettingsGroup, SettingsRow } = await import('../../src/components/ui/settings-group');

let view: ReactTestRenderer;
const page = () => <DictationProvider><RecordingWindowProvider><SettingsDialog /></RecordingWindowProvider></DictationProvider>;
const settle = async () => { for (let turn = 0; turn < 3; turn++) await act(async () => { await new Promise((done) => setTimeout(done)); }); };
const open = async (next: SettingsSection) => {
  section = next;
  await act(async () => { if (view) view.update(page()); else view = create(page()); });
  await settle();
};
const words = (node: ReactTestInstance | string): string => (typeof node === 'string' ? node : node.children.map(words).join(''));
const list = () => view.root.findByProps({ 'aria-label': 'Settings' });
const listed = () => list().findAllByType('button').map(words);
/** What scrolls beside the list */
const content = () => view.root.find(({ type, props }) => type === 'div' && String(props.className).includes('overflow-y-scroll'));
const rows = () => content().findAllByType(SettingsRow).map(({ props }) => String(props.label));
const titles = () => content().findAllByType(SettingsGroup).map(({ props }) => props.title).filter((title) => typeof title === 'string');

beforeEach(() => {
  isMac = true;
  openSettings.mockClear();
  const localStorage = { getItem: () => null, setItem() {}, removeItem() {} };
  Object.defineProperty(globalThis, 'localStorage', { configurable: true, value: localStorage });
  Object.defineProperty(globalThis, 'window', { configurable: true, value: Object.assign(new EventTarget(), {
    setTimeout, clearTimeout, localStorage, location: { href: 'http://localhost/' }, matchMedia: () => ({ matches: false, addEventListener() {}, removeEventListener() {} }),
  }) });
});
afterEach(async () => {
  await act(async () => { view.unmount(); });
  view = undefined as unknown as ReactTestRenderer;
});

/** The sections that are not only one list of models or of texts */
const ROWS: Partial<Record<SettingsSection, string[]>> = {
  appearance: ['Theme', 'Style', 'Keep on screen', 'Live text'],
  sound: ['Microphone', 'System audio', 'Turn the microphone up', 'Sound effects', 'Volume of the effects', 'Other sound', 'Capture of system audio'],
  shortcuts: [
    'Dictate', 'Extra key', 'Extra key to start and stop', 'Mouse button', 'Next mode', 'Insert and send', 'Extra key to insert and send', 'Cancel',
    'Start and stop from any app', 'Speak an answer',
  ],
  application: [
    'Open Tandem at login', 'Show in the Dock', 'Notifications', 'Keep the screen on', 'Keep dictations',
    'Look for a new version once a day', 'Version 1.0.0', 'Tandem 1.1.0 is out', 'Recordings', 'Meetings and transcripts', 'Models',
  ],
  recording: [
    'Save audio recordings', 'Recordings folder', 'File format', 'Identify speakers after recording', 'Recognize people by voice', 'Delete all voices',
    'After the recording, write it with', 'Tell the others apart while recording',
    'Remind me to inform participants', 'When a call starts', 'Remind me of meetings', 'Next meeting in the menu bar', 'Use titles and names for recordings',
  ],
  'text-input': ['Insert where the cursor is', 'Type instead of pasting', 'Keep what I have copied', 'Show dictations to clipboard managers', 'Hold Shift to send'],
  agents: ['Claude Code'],
  claude: [
    'Write summaries with Claude', 'Let Claude read meetings', 'Let Claude read dictations', 'Let Claude change the vocabulary', 'Let Claude change replacements', 'Claude Desktop', 'Claude Code in a terminal',
  ],
  other: [
    'Dictate with a click in the menu bar', 'Keep the window open', 'Draw on the screen', 'Shorten long pauses', 'Make quiet speech louder', 'Let links control dictation', 'The command “tandem”',
    'Run a script after each dictation', 'Import old dictations', 'Import Audio & Retranscribe',
  ],
};

test('every setting is in its section, and only there', async () => {
  const all: string[] = [];
  for (const { id } of ALL_SECTIONS) {
    await open(id);
    if (ROWS[id]) expect([id, rows()]).toEqual([id, ROWS[id]!]);
    all.push(...rows());
  }
  expect(all).toContain('Keep the model ready');
  expect(all.filter((label) => label === 'Find tasks')).toHaveLength(1);
  expect(all.filter((label) => Object.values(ROWS).flat().includes(label)).sort()).toEqual(Object.values(ROWS).flat().sort());
});

test('the list has two named groups, and About at the end', async () => {
  await open('summary');
  expect(listed()).toEqual([
    'Appearance', 'Sound', 'Shortcuts', 'Application', 'Models', 'Recording', 'Transcription', 'Summary', 'Text input', 'Agents', 'Claude', 'Other', 'About Tandem',
  ]);
  const groups = list().findAll(({ type, props }) => type === 'div' && props.role === 'group').map((group) => {
    // The name for a screen reader is the heading, which is no button
    const heading = group.findByProps({ id: group.props['aria-labelledby'] });
    expect(heading.type).toBe('h3');
    return [words(heading), group.findAllByType('button').length];
  });
  expect(groups).toEqual([['Meetings', 3], ['Advanced', 4]]);
  expect(list().findAllByProps({ 'aria-current': 'page' }).map(words)).toEqual(['Summary']);
  await act(async () => { list().findAllByType('button')[2].props.onClick(); });
  expect(openSettings.mock.calls).toEqual([['shortcuts']]);
});

test('another section fades in at its top, and a change in the open one moves nothing', async () => {
  await open('sound');
  const before = content();
  expect(before.props.className.split(' ')).toEqual(expect.arrayContaining(['animate-in', 'fade-in', 'duration-150', 'ease-out']));
  await open('sound');
  expect(content()).toBe(before);
  // A new element, so neither its place nor its fade is that of the last one
  await open('shortcuts');
  expect(content()).not.toBe(before);
});

test('other systems have no section without a setting', async () => {
  isMac = false;
  await open('appearance');
  expect(listed()).toEqual(['Appearance', 'Sound', 'Application', 'Models', 'Recording', 'Transcription', 'Summary', 'Claude', 'Other', 'About Tandem']);
  for (const { id, isMacOnly } of ALL_SECTIONS) {
    await open(id);
    // What is not there is not empty: the first one is shown
    if (isMacOnly) expect([id, ...rows()]).toEqual([id, 'Theme']);
    else expect([id, rows().length > 0]).toEqual([id, true]);
  }
  await open('application');
  expect(rows()).toEqual(['Open Tandem at login', 'Notifications', 'Recordings', 'Meetings and transcripts', 'Models']);
  await open('other');
  expect(rows()).toEqual(['Import Audio & Retranscribe']);
});

const root = join(import.meta.dir, '../../..');
/** Documents, texts of the app and scripts, by their places in the repository */
const texts = [
  ...['README.md', 'PRIVACY_POLICY.md', 'AGENTS.md', 'CONTRIBUTING.md'],
  ...['docs', 'scripts/launchers', 'frontend/src', 'frontend/src-tauri/src', 'frontend/src-tauri/recording-window', 'frontend/src-tauri/templates']
    .flatMap((folder) => (readdirSync(join(root, folder), { recursive: true }) as string[]).map((name) => join(folder, name))),
].filter((name) => /\.(md|tsx?|rs|swift|sh)$/.test(name));
/** Such as "Settings > Sound > Microphones", also in bold and in JSX. What comes after "Settings >" is in the first group. */
const PLACE = /(?<!System )\bSettings\*{0,2}\s+(?:>|&gt;|→)\s+\*{0,2}(?=([^\n]+))/g;
/** Raycast has settings too */
const isOurs = (place: string) => !place.startsWith('Extensions > Script Commands');
const startsWith = (text: string, name: string) => text.startsWith(name) && !/^[\p{L}\p{N}]/u.test(text.slice(name.length));

test('every place that a document or a text names exists', async () => {
  const known = new Map<string, string[]>();
  for (const { id, label } of ALL_SECTIONS) {
    await open(id);
    known.set(label, [...rows(), ...titles()]);
  }
  const found = texts.flatMap((name) => [...readFileSync(join(root, name), 'utf8').matchAll(PLACE)].map(([, place]) => ({ name, place })).filter(({ place }) => isOurs(place)));
  expect(found.length).toBeGreaterThan(50);
  const wrong = found.filter(({ place }) => {
    const label = [...known.keys()].find((each) => startsWith(place, each));
    if (!label) return true;
    const [, row] = /^\*{0,2}\s+(?:>|&gt;|→)\s+\*{0,2}(.+)/.exec(place.slice(label.length)) ?? [];
    return row !== undefined && !known.get(label)!.some((each) => startsWith(row, each));
  });
  expect(wrong.map(({ name, place }) => `${name}: Settings > ${place.slice(0, 60)}`)).toEqual([]);
});
