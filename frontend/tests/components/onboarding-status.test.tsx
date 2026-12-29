import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const originalCore = { ...await import('@tauri-apps/api/core') };
const originalEvent = { ...await import('@tauri-apps/api/event') };
afterAll(() => {
  mock.module('@tauri-apps/api/core', () => originalCore);
  mock.module('@tauri-apps/api/event', () => originalEvent);
});

/** The file of Rust */
let stored: { completed: boolean; current_step: number } | null;
let fail = false;
const listeners = new Map<string, (event: { payload: unknown }) => void>();
mock.module('@tauri-apps/api/core', () => ({
  ...originalCore,
  invoke: async (command: string, args?: any): Promise<unknown> => {
    if (command === 'get_onboarding_status') return stored && { version: '1.0', last_updated: '', model_status: { parakeet: 'downloaded', summary: '' }, ...stored };
    if (command === 'save_onboarding_status_cmd') stored = { completed: args.status.completed, current_step: args.status.current_step };
    if (command === 'complete_onboarding') {
      if (fail) throw new Error('no');
      stored = { completed: true, current_step: 4 };
    }
    return command === 'parakeet_get_available_models' ? [] : command === 'builtin_ai_get_recommended_model' ? 'small' : false;
  },
}));
mock.module('@tauri-apps/api/event', () => ({
  ...originalEvent,
  listen: async (event: string, listener: (event: { payload: unknown }) => void) => {
    listeners.set(event, listener);
    return () => {};
  },
}));
const { OnboardingProvider, useOnboarding } = await import('../../src/contexts/OnboardingContext');

let setup: ReturnType<typeof useOnboarding>;
let view: ReactTestRenderer;
const Probe = () => { setup = useOnboarding(); return null; };
const open = (status: typeof stored) => act(async () => {
  stored = status;
  view = create(<OnboardingProvider><Probe /></OnboardingProvider>);
});
/** Longer than the pause before a change is saved */
const wait = () => act(async () => { await new Promise((done) => setTimeout(done, 1100)); });

beforeEach(() => { fail = false; });
afterEach(async () => { await act(async () => { view.unmount(); }); });

test('nothing after the completed setup makes it unfinished again', async () => {
  await open({ completed: false, current_step: 4 });
  expect(setup.currentStep).toBe(4);
  await act(async () => {
    await setup.completeOnboarding();
    setup.goToStep(5);
  });
  expect(setup.currentStep).toBe(5);
  // Things that are saved while the setup is not finished
  await act(async () => { listeners.get('parakeet-model-download-complete')!({ payload: { modelName: 'parakeet-tdt-0.6b-v3-int8' } }); });
  await act(async () => { setup.goPrevious(); });
  await wait();
  expect(stored).toEqual({ completed: true, current_step: 4 });
});

test('a finished file of an older version stays as it is', async () => {
  await open({ completed: true, current_step: 4 });
  await act(async () => { setup.setPermissionStatus('microphone', 'denied'); });
  await wait();
  expect(stored).toEqual({ completed: true, current_step: 4 });
});

test('only the end of the permissions leads to dictation', async () => {
  await open({ completed: false, current_step: 4 });
  // A second click on the button of the step before
  await act(async () => { setup.goNext(); });
  expect(setup.currentStep).toBe(4);
  fail = true;
  let hasFailed = false;
  await act(async () => { await setup.completeOnboarding().catch(() => { hasFailed = true; }); });
  expect(hasFailed).toBe(true);
  await wait();
  expect(stored).toEqual({ completed: false, current_step: 4 });
});

test('an unfinished file of an older version goes on with the download', async () => {
  await open({ completed: false, current_step: 5 });
  expect(setup.currentStep).toBe(3);
});
