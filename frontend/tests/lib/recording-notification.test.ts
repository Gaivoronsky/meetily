import { afterAll, beforeEach, expect, mock, test } from 'bun:test';

const modules = ['@tauri-apps/api/core', '@tauri-apps/plugin-store'];
const originals = await Promise.all(modules.map(async (name) => ({ ...await import(name) })));
const frame = Object.getOwnPropertyDescriptor(globalThis, 'requestAnimationFrame');
Object.defineProperty(globalThis, 'requestAnimationFrame', { configurable: true, writable: true, value: (run: () => void) => { run(); return 0; } });
afterAll(() => {
  modules.forEach((name, index) => mock.module(name, () => originals[index]));
  if (frame) Object.defineProperty(globalThis, 'requestAnimationFrame', frame); else Reflect.deleteProperty(globalThis, 'requestAnimationFrame');
});

let isRecording: boolean, saved: Record<string, unknown>;
mock.module(modules[0], () => ({ ...originals[0], invoke: async () => isRecording }));
mock.module(modules[1], () => ({ ...originals[1], Store: { load: async () => ({
  get: async (key: string) => saved[key], set: async (key: string, value: unknown) => { saved[key] = value; }, save: async () => {},
}) } }));
const { toast } = await import('sonner');
const { dismissRecordingNotification, showRecordingNotification } = await import('../../src/lib/recordingNotification');
const shown = () => toast.getToasts().filter((message) => 'title' in message && message.title === 'Tell the others that you are recording');
beforeEach(() => { toast.dismiss(); [isRecording, saved] = [true, {}]; });

test('the reminder comes with a recording and goes with it', async () => {
  await showRecordingNotification();
  expect(shown()).toHaveLength(1);
  dismissRecordingNotification();
  expect(shown()).toHaveLength(0);
  // Cancelled while it started
  isRecording = false;
  await showRecordingNotification();
  expect(shown()).toHaveLength(0);
});

test('one click, and there is no reminder any more', async () => {
  await showRecordingNotification();
  const [message] = shown() as unknown as { cancel: { onClick: () => void } }[];
  message.cancel.onClick();
  await new Promise((done) => setTimeout(done));
  expect(saved).toEqual({ show_recording_notification: false });
  dismissRecordingNotification();
  await showRecordingNotification();
  expect(shown()).toHaveLength(0);
});
