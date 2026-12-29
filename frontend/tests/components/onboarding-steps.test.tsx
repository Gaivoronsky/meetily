import React from 'react';
import { afterAll, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const originalCore = { ...await import('@tauri-apps/api/core') };
const originalEvent = { ...await import('@tauri-apps/api/event') };
const originalSonner = { ...await import('sonner') };
const originalOnboarding = { ...await import('../../src/contexts/OnboardingContext') };
afterAll(() => {
  mock.module('@tauri-apps/api/core', () => originalCore);
  mock.module('@tauri-apps/api/event', () => originalEvent);
  mock.module('sonner', () => originalSonner);
  mock.module('../../src/contexts/OnboardingContext', () => originalOnboarding);
});

let microphone = 'not_determined';
let fail = false;
const listeners = new Map<string, (event: { payload: unknown }) => void>();
const invoke = mock(async (_command: string, _args?: unknown): Promise<unknown> => {
  if (fail) throw new Error('no');
  return false;
});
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
    goPrevious: () => {},
    parakeetDownloaded: false,
    parakeetProgressInfo: { percent: 43, downloadedMb: 288, totalMb: 670, speedMbps: 12 },
    setParakeetDownloaded: () => {},
    startBackgroundDownloads: async () => {},
    completeOnboarding: async () => {},
    permissions: { microphone, systemAudio: 'authorized', screenRecording: 'not_determined' },
    setPermissionStatus,
    setPermissionsSkipped: () => {},
  }),
}));
const { PermissionsStep } = await import('../../src/components/onboarding/steps/PermissionsStep');
const { DownloadProgressStep } = await import('../../src/components/onboarding/steps/DownloadProgressStep');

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
  fail = false;
  for (const spy of [invoke, error, setPermissionStatus]) spy.mockClear();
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
