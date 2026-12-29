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
const listeners = new Map<string, (event: { payload: unknown }) => void>();
const invoke = mock(async (command: string, args?: any): Promise<unknown> => {
  if (fail) throw new Error('no');
  if (command === 'get_dictation_overview') return structuredClone(dictation);
  if (command === 'get_dictation_stats') return { words: 0, duration_ms: 0 };
  if (command === 'set_dictation_settings') Object.assign(dictation, structuredClone(args));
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
const click = (view: ReactTestRenderer, label: string) => act(async () => {
  view.root.find((node) => node.type === 'button' && node.props.children === label).props.onClick();
});
beforeEach(() => {
  microphone = 'not_determined';
  systemAudio = 'authorized';
  [fail, isAllowed] = [false, false];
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
  expect(invoke).not.toHaveBeenCalled();
  await click(view, 'Enable');
  expect(invoke.mock.calls).toEqual([['trigger_microphone_permission']]);
  expect(setPermissionStatus).toHaveBeenCalledWith('microphone', 'denied');
});

test('the microphone can be tested as soon as it is allowed, but is not opened by itself', async () => {
  expect(JSON.stringify((await show(<PermissionsStep />)).toJSON())).not.toContain('Test microphone');
  microphone = 'authorized';
  const view = await show(<PermissionsStep />);
  expect(JSON.stringify(view.toJSON())).toContain('Test microphone');
  expect(invoke).not.toHaveBeenCalled();
});

test('a denied permission opens its page of System Settings, or tells where it is', async () => {
  microphone = 'denied';
  const view = await show(<PermissionsStep />);
  await click(view, 'Open Settings');
  expect(invoke.mock.calls).toEqual([['open_system_settings', { preferencePane: 'Privacy_Microphone' }]]);
  expect(error).not.toHaveBeenCalled();
  fail = true;
  await click(view, 'Open Settings');
  expect(error.mock.calls[0][1]?.description).toContain('Privacy & Security > Microphone');
});

test('a microphone that is allowed in System Settings is noticed on the way back', async () => {
  const comeBack = () => act(async () => { window.dispatchEvent(new Event('focus')); });
  let view = await show(<PermissionsStep />);
  await comeBack();
  expect(invoke).not.toHaveBeenCalled();
  await act(async () => { view.unmount(); });
  microphone = 'denied';
  view = await show(<PermissionsStep />);
  await comeBack();
  expect(invoke.mock.calls).toEqual([['trigger_microphone_permission']]);
  expect(setPermissionStatus).not.toHaveBeenCalled();
  isAllowed = true;
  await comeBack();
  expect(setPermissionStatus).toHaveBeenCalledWith('microphone', 'authorized');
  await act(async () => { view.unmount(); });
});

test('the setup is completed before the choices of dictation, so nobody sees it again', async () => {
  microphone = 'authorized';
  let view = await show(<PermissionsStep />);
  await click(view, 'Continue');
  expect(completeOnboarding).toHaveBeenCalledTimes(1);
  expect(goToStep.mock.calls).toEqual([[5]]);
  expect(reload).not.toHaveBeenCalled();
  systemAudio = 'denied';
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
  expect(error.mock.calls[0][0]).toBe('Failed to complete setup');
  expect(goToStep).not.toHaveBeenCalled();
  expect(reload).not.toHaveBeenCalled();
});

const commands = () => invoke.mock.calls.map(([command]) => command).filter((command) => !command.startsWith('get_'));
const showDictation = () => show(<DictationProvider><DictationStep /></DictationProvider>);

test('the step for dictation asks and sets nothing by itself, and can be left', async () => {
  const view = await showDictation();
  const screen = JSON.stringify(view.toJSON());
  expect(screen).toContain('Speak with Right Command');
  expect(screen).toContain('press Option+Space and speak');
  expect(commands()).toEqual([]);
  await click(view, 'Finish setup');
  expect(reload).toHaveBeenCalledTimes(1);
  expect(commands()).toEqual([]);
  expect(dictation.settings.push_to_talk).toBeNull();
});

test('Accessibility is asked for after a click, and the key is set after the switch', async () => {
  const view = await showDictation();
  dictation.trusted = true;
  await click(view, 'Enable');
  expect(commands()).toEqual(['ask_for_dictation_permission']);
  expect(JSON.stringify(view.toJSON())).toContain('Allowed');
  const turn = (isOn: boolean) => act(async () => {
    view.root.findAll((node) => typeof node.props.onCheckedChange === 'function')[0].props.onCheckedChange(isOn);
  });
  await turn(true);
  expect(dictation.settings).toMatchObject({ push_to_talk: 'MetaRight', shortcut: 'alt+Space' });
  expect(JSON.stringify(view.toJSON())).toContain('hold Right Command and speak');
  await turn(false);
  expect(dictation.settings.push_to_talk).toBeNull();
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
