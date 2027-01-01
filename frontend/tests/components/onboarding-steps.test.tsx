import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
import { newMode } from '../../src/lib/dictation';

const originalCore = { ...await import('@tauri-apps/api/core') };
const originalEvent = { ...await import('@tauri-apps/api/event') };
const originalSonner = { ...await import('sonner') };
const originalOnboarding = { ...await import('../../src/contexts/OnboardingContext') };
const originalWindow = Object.getOwnPropertyDescriptor(globalThis, 'window');
afterAll(() => {
  if (originalWindow) Object.defineProperty(globalThis, 'window', originalWindow);
  else Reflect.deleteProperty(globalThis, 'window');
  mock.module('@tauri-apps/api/core', () => originalCore);
  mock.module('@tauri-apps/api/event', () => originalEvent);
  mock.module('sonner', () => originalSonner);
  mock.module('../../src/contexts/OnboardingContext', () => originalOnboarding);
});

let microphone = 'not_determined';
let systemAudio = 'authorized';
let fail = false;
let isAllowed = false;
/** What Rust knows about dictation */
let dictation: any;
/** And about calls */
let calls: { supported: boolean; chosen: boolean };
const listeners = new Map<string, (event: { payload: unknown }) => void>();
const invoke = mock(async (command: string, args?: any): Promise<unknown> => {
  if (fail) throw new Error('no');
  if (command === 'get_dictation_overview') return structuredClone(dictation);
  if (command === 'get_call_settings') return calls;
  if (command === 'get_dictation_stats') return { words: 0, duration_ms: 0 };
  if (command === 'set_dictation_settings' || command === 'set_dictation_modes') Object.assign(dictation, structuredClone(args));
  return isAllowed;
});
const goToStep = mock((_step: number) => {});
const completeOnboarding = mock(async () => { if (fail) throw new Error('no'); });
const reload = mock(() => {});
const error = mock((_message: string, _options?: { description?: string }) => {});
const setPermissionStatus = mock((_permission: string, _status: string) => {});
mock.module('@tauri-apps/api/core', () => ({ ...originalCore, invoke }));
mock.module('@tauri-apps/api/event', () => ({
  ...originalEvent,
  listen: async (event: string, listener: (event: { payload: unknown }) => void) => {
    listeners.set(event, listener);
    return () => {};
  },
}));
mock.module('sonner', () => ({ ...originalSonner, toast: { ...originalSonner.toast, error } }));
mock.module('../../src/contexts/OnboardingContext', () => ({
  ...originalOnboarding,
  useOnboarding: () => ({
    goNext: () => {},
    goToStep,
    goPrevious: () => {},
    parakeetDownloaded: false,
    parakeetProgressInfo: { percent: 43, downloadedMb: 288, totalMb: 670, speedMbps: 12 },
    setParakeetDownloaded: () => {},
    startBackgroundDownloads: async () => {},
    completeOnboarding,
    permissions: { microphone, systemAudio, screenRecording: 'not_determined' },
    setPermissionStatus,
    setPermissionsSkipped: () => {},
  }),
}));
const { PermissionsStep } = await import('../../src/components/onboarding/steps/PermissionsStep');
const { DownloadProgressStep } = await import('../../src/components/onboarding/steps/DownloadProgressStep');
const { DictationStep } = await import('../../src/components/onboarding/steps/DictationStep');
const { DictationProvider } = await import('../../src/contexts/DictationContext');

async function show(step: React.ReactElement): Promise<ReactTestRenderer> {
  let view!: ReactTestRenderer;
  await act(async () => { view = create(step); });
  return view;
}
const commands = () => invoke.mock.calls.map(([command]) => command).filter((command) => !command.startsWith('get_'));
const click = (view: ReactTestRenderer, label: string) => act(async () => {
  view.root.find((node) => node.type === 'button' && node.props.children === label).props.onClick();
});
beforeEach(() => {
  microphone = 'not_determined';
  systemAudio = 'authorized';
  [fail, isAllowed] = [false, false];
  calls = { supported: false, chosen: false };
  dictation = {
    supported: true, trusted: false, sees_screen: false, vocabulary: [], modes: { active: 'a', modes: [newMode('voice_to_text', 'a')] },
    settings: { shortcut: 'alt+Space', push_to_talk: null, mouse_button: null, send_key: null },
  };
  for (const spy of [invoke, error, setPermissionStatus, goToStep, completeOnboarding, reload]) spy.mockClear();
  Object.defineProperty(globalThis, 'window', { configurable: true, value: Object.assign(new EventTarget(), { location: { reload } }) });
});
afterEach(() => {
  if (originalWindow) Object.defineProperty(globalThis, 'window', originalWindow); else delete (globalThis as any).window;
});

test('a permission is requested only after a click', async () => {
  const view = await show(<PermissionsStep />);
  expect(commands()).toEqual([]);
  await click(view, 'Enable');
  expect(commands()).toEqual(['trigger_microphone_permission']);
  expect(setPermissionStatus).toHaveBeenCalledWith('microphone', 'denied');
});

test('the microphone can be tested as soon as it is allowed, but is not opened by itself', async () => {
  expect(JSON.stringify((await show(<PermissionsStep />)).toJSON())).not.toContain('Test microphone');
  microphone = 'authorized';
  const view = await show(<PermissionsStep />);
  expect(JSON.stringify(view.toJSON())).toContain('Test microphone');
  expect(commands()).toEqual([]);
});

test('a denied permission opens its page of System Settings, or tells where it is', async () => {
  microphone = 'denied';
  const view = await show(<PermissionsStep />);
  await click(view, 'Open Settings');
  expect(invoke.mock.calls.slice(1)).toEqual([['open_system_settings', { preferencePane: 'Privacy_Microphone' }]]);
  expect(error).not.toHaveBeenCalled();
  fail = true;
  await click(view, 'Open Settings');
  expect(error.mock.calls[0][1]?.description).toContain('Privacy & Security > Microphone');
});

test('a microphone that is allowed in System Settings is noticed on the way back', async () => {
  const comeBack = () => act(async () => { window.dispatchEvent(new Event('focus')); });
  let view = await show(<PermissionsStep />);
  await comeBack();
  expect(commands()).toEqual([]);
  await act(async () => { view.unmount(); });
  microphone = 'denied';
  view = await show(<PermissionsStep />);
  await comeBack();
  expect(commands()).toEqual(['trigger_microphone_permission']);
  expect(setPermissionStatus).not.toHaveBeenCalled();
  isAllowed = true;
  await comeBack();
  expect(setPermissionStatus).toHaveBeenCalledWith('microphone', 'authorized');
  await act(async () => { view.unmount(); });
});

test('the test of the microphone answers the click that has allowed it', async () => {
  const view = await show(<PermissionsStep />);
  isAllowed = true;
  setPermissionStatus.mockImplementationOnce((_permission, status) => { microphone = status; });
  await click(view, 'Enable');
  // The page also reads the choice about calls
  const done = invoke.mock.calls.filter(([command]) => !command.startsWith('get_'));
  expect(done).toEqual([['trigger_microphone_permission'], ['start_audio_level_monitoring', { deviceName: null }]]);
  await act(async () => { view.unmount(); });
  expect(invoke.mock.calls.at(-1)).toEqual(['stop_audio_level_monitoring', undefined]);
});

test('the microphone alone is enough to go on, and nothing else is', async () => {
  const main = (view: ReactTestRenderer) => view.root.find((node) => node.type === 'button' && node.props.children === 'Continue').props;
  expect(main(await show(<PermissionsStep />)).disabled).toBe(true);
  microphone = 'authorized';
  for (const status of ['not_determined', 'denied']) {
    systemAudio = status;
    const view = await show(<PermissionsStep />);
    expect(main(view).disabled).toBe(false);
    expect(JSON.stringify(view.toJSON())).toContain('only your side of a call');
  }
});

test('the setup is completed before the choices of dictation, so nobody sees it again', async () => {
  microphone = 'authorized';
  let view = await show(<PermissionsStep />);
  await click(view, 'Continue');
  expect(completeOnboarding).toHaveBeenCalledTimes(1);
  expect(goToStep.mock.calls).toEqual([[5]]);
  expect(reload).not.toHaveBeenCalled();
  microphone = 'denied';
  view = await show(<PermissionsStep />);
  await click(view, "I'll do this later");
  expect(completeOnboarding).toHaveBeenCalledTimes(2);
  expect(goToStep).toHaveBeenCalledTimes(1);
  expect(reload).toHaveBeenCalledTimes(1);
});

test('a setup that could not be completed stays where it is', async () => {
  microphone = 'authorized';
  fail = true;
  await click(await show(<PermissionsStep />), 'Continue');
  expect(error.mock.calls[0][0]).toBe('Could not finish the setup');
  expect(goToStep).not.toHaveBeenCalled();
  expect(reload).not.toHaveBeenCalled();
});

const saysCalls = (view: ReactTestRenderer) => JSON.stringify(view.toJSON()).includes('Offer to record calls');
const savedCalls = () => invoke.mock.calls.filter(([command]) => command === 'set_call_offers').map(([, args]) => args);

test('a new installation offers to record calls, unless that is turned off here', async () => {
  microphone = 'authorized';
  calls = { supported: true, chosen: false };
  let view = await show(<PermissionsStep />);
  expect(saysCalls(view)).toBe(true);
  expect(savedCalls()).toEqual([]);
  await click(view, 'Continue');
  expect(savedCalls()).toEqual([{ enabled: true, automatic: false }]);
  view = await show(<PermissionsStep />);
  await act(async () => { view.root.findAll((node) => typeof node.props.onCheckedChange === 'function')[0].props.onCheckedChange(false); });
  await click(view, "I'll do this later");
  expect(savedCalls()[1]).toEqual({ enabled: false, automatic: false });
});

test('what was chosen for calls before is neither asked nor changed', async () => {
  microphone = 'authorized';
  calls = { supported: true, chosen: true };
  const view = await show(<PermissionsStep />);
  expect(saysCalls(view)).toBe(false);
  await click(view, 'Continue');
  expect(completeOnboarding).toHaveBeenCalledTimes(1);
  expect(savedCalls()).toEqual([]);
});

const showDictation = () => show(<DictationProvider><DictationStep /></DictationProvider>);

test('the step for dictation asks and sets nothing by itself, and can be left', async () => {
  const view = await showDictation();
  const screen = JSON.stringify(view.toJSON());
  expect(['Right Command', 'Right Option', 'Right Control', 'Fn'].every((name) => screen.includes(`"aria-label":"${name}"`))).toBe(true);
  expect(screen).toContain('press Option+Space and speak');
  expect(commands()).toEqual([]);
  await click(view, 'Finish setup');
  expect(reload).toHaveBeenCalledTimes(1);
  expect(commands()).toEqual([]);
  expect(dictation.settings.push_to_talk).toBeNull();
});

test('the setup tells where Tandem is without an icon in the Dock', async () => {
  expect(JSON.stringify((await showDictation()).toJSON())).toContain('stays in the menu bar');
  dictation.settings.shows_in_dock = true;
  expect(JSON.stringify((await showDictation()).toJSON())).not.toContain('stays in the menu bar');
});

test('a second setup does not give the key that starts and stops to the key that is held', async () => {
  const free = (view: ReactTestRenderer) => view.root.findAll((node) => node.type === 'button' && node.props.role === 'tab' && !node.props.disabled)
    .map((node) => node.props['aria-label'] ?? 'None');
  expect(free(await showDictation())).toEqual(['None', 'Right Command', 'Right Option', 'Right Control', 'Fn']);
  dictation.settings.toggle_key = 'Fn';
  const view = await showDictation();
  expect(free(view)).toEqual(['None', 'Right Command', 'Right Option', 'Right Control']);
  expect(JSON.stringify(view.toJSON())).toContain('A short tap does nothing.');
});

test('Accessibility is asked for after a click, and the key is the one that was chosen', async () => {
  const view = await showDictation();
  dictation.trusted = true;
  await click(view, 'Enable');
  expect(commands()).toEqual(['ask_for_dictation_permission']);
  expect(JSON.stringify(view.toJSON())).toContain('Allowed');
  const choose = (key: string) => act(async () => {
    view.root.findAll((node) => typeof node.props.onValueChange === 'function')[0].props.onValueChange(key);
  });
  await choose('Fn');
  expect(dictation.settings).toMatchObject({ push_to_talk: 'Fn', shortcut: 'alt+Space' });
  expect(JSON.stringify(view.toJSON())).toContain('hold Fn and speak');
  await choose('off');
  expect(dictation.settings.push_to_talk).toBeNull();
});

test('cleaning up is offered only with a model that is ready, and is a choice', async () => {
  expect(JSON.stringify((await showDictation()).toJSON())).not.toContain('Clean up');
  const step = (languageModel: string) => show(<DictationProvider><DictationStep languageModel={languageModel} /></DictationProvider>);
  const view = await step('haiku');
  const screen = () => JSON.stringify(view.toJSON());
  expect(screen()).toContain('sent to Anthropic through your Claude account');
  const first = structuredClone(dictation.modes);
  const isOn = () => view.root.findAllByProps({ 'aria-label': 'Clean up what I say', role: 'switch' })[0].props['aria-checked'];
  const turn = (value: boolean) => act(async () => { view.root.findAllByProps({ 'aria-label': 'Clean up what I say' })[0].props.onCheckedChange(value); });
  expect(isOn()).toBe(false);
  expect(commands()).toEqual([]);
  await turn(true);
  expect(dictation.modes).toMatchObject({ active: 'message', modes: [{ id: 'a', preset: 'voice_to_text' }, { preset: 'message', language_model: 'haiku' }] });
  expect(isOn()).toBe(true);
  await turn(false);
  expect(dictation.modes).toEqual(first);

  const localView = await step('builtin-ai/gemma3:1b');
  const local = JSON.stringify(localView.toJSON());
  expect(local).toContain('runs on this computer');
  expect(local).not.toContain('Anthropic');
  await act(async () => { localView.root.findAllByProps({ 'aria-label': 'Clean up what I say' })[0].props.onCheckedChange(true); });
  expect(dictation.modes.modes[1].language_model).toBe('builtin-ai/gemma3:1b');
  // The setup can come again, and a switch there would take away what the user has made of the mode since
  dictation.modes.modes[1].instructions = 'My own';
  expect(JSON.stringify((await step('haiku')).toJSON())).not.toContain('Clean up');
  // Who has own modes already has chosen
  dictation.modes.modes.push(newMode('note', 'b'));
  expect(JSON.stringify((await step('haiku')).toJSON())).not.toContain('Clean up');
});

test('coming back to the download does not show the running one as failed', async () => {
  const view = await show(<DownloadProgressStep />);
  expect(JSON.stringify(view.toJSON())).toContain('43%');
  const fails = (message: string) => act(async () => {
    listeners.get('parakeet-model-download-error')!({
      payload: { modelName: 'parakeet-tdt-0.6b-v3-int8', error: message },
    });
  });
  await fails('Download already in progress for model: parakeet-tdt-0.6b-v3-int8');
  expect(JSON.stringify(view.toJSON())).not.toContain('The download failed');
  await fails('connection reset');
  expect(JSON.stringify(view.toJSON())).toContain('The download failed');
  expect(JSON.stringify(view.toJSON())).toContain('connection reset');
});
