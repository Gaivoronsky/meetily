import React from 'react';
import { afterAll, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const originalCore = { ...await import('@tauri-apps/api/core') };
const originalEvent = { ...await import('@tauri-apps/api/event') };
const originalNavigation = { ...await import('next/navigation') };
const originalSonner = { ...await import('sonner') };
const originalDialog = { ...await import('../../src/components/ui/dialog') };
const originalSidebar = { ...await import('../../src/components/Sidebar/SidebarProvider') };
const originalConfig = { ...await import('../../src/contexts/ConfigContext') };
afterAll(() => {
  mock.module('@tauri-apps/api/core', () => originalCore);
  mock.module('@tauri-apps/api/event', () => originalEvent);
  mock.module('next/navigation', () => originalNavigation);
  mock.module('sonner', () => originalSonner);
  mock.module('../../src/components/ui/dialog', () => originalDialog);
  mock.module('../../src/components/Sidebar/SidebarProvider', () => originalSidebar);
  mock.module('../../src/contexts/ConfigContext', () => originalConfig);
});

const listeners = new Map<string, (event: { payload: unknown }) => unknown>();
let isValid = true;
const invoke = mock(async (command: string, args?: { path?: string }): Promise<unknown> => {
  if (command === 'validate_audio_file_command') {
    if (!isValid) throw 'Unsupported codec';
    return { path: args?.path, filename: args?.path, duration_seconds: 65, size_bytes: 2048, format: 'M4A' };
  }
  return command.endsWith('_get_available_models') ? [] : null;
});
const push = mock((_url: string) => {});
const info = mock((_message: string) => {});
const warning = mock((_message: string) => {});
const Pass = ({ children }: { children?: React.ReactNode }) => <>{children}</>;
mock.module('@tauri-apps/api/core', () => ({ ...originalCore, invoke }));
mock.module('@tauri-apps/api/event', () => ({
  ...originalEvent,
  listen: async (event: string, listener: (event: { payload: unknown }) => unknown) => {
    listeners.set(event, listener);
    return () => { listeners.delete(event); };
  },
}));
mock.module('next/navigation', () => ({ ...originalNavigation, useRouter: () => ({ push }) }));
mock.module('sonner', () => ({ ...originalSonner, toast: { ...originalSonner.toast, info, warning } }));
// The real dialog needs a browser to open
mock.module('../../src/components/ui/dialog', () => ({
  ...originalDialog,
  Dialog: ({ open, children }: { open: boolean; children: React.ReactNode }) => (open ? <>{children}</> : null),
  DialogContent: Pass, DialogHeader: Pass, DialogTitle: Pass, DialogDescription: Pass,
}));
mock.module('../../src/components/Sidebar/SidebarProvider', () => ({
  ...originalSidebar, useSidebar: () => ({ refetchMeetings: () => {} }),
}));
const transcriptModelConfig = { provider: 'parakeet', model: 'v3' };
mock.module('../../src/contexts/ConfigContext', () => ({
  ...originalConfig, useConfig: () => ({ selectedLanguage: 'auto', transcriptModelConfig }),
}));
const { ImportAudioDialog } = await import('../../src/components/ImportAudio');

const dialog = (path: string) => <ImportAudioDialog open onOpenChange={() => {}} preselectedFile={{ path }} />;
async function show(path: string): Promise<ReactTestRenderer> {
  let view!: ReactTestRenderer;
  await act(async () => { view = create(dialog(path)); });
  return view;
}
const drop = (view: ReactTestRenderer, path: string) => act(async () => { view.update(dialog(path)); });
const click = (view: ReactTestRenderer, label: string) => act(async () => {
  view.root.find((node) => node.type === 'button' && node.props.children === label).props.onClick();
});
const emit = (event: string, payload: unknown) => act(async () => { await listeners.get(event)!({ payload }); });
const screen = (view: ReactTestRenderer) => JSON.stringify(view.toJSON());
const checked = () => invoke.mock.calls.filter(([command]) => command === 'validate_audio_file_command').length;
beforeEach(() => {
  isValid = true;
  for (const spy of [invoke, push, info, warning]) spy.mockClear();
});

test('a file dropped on the open dialog replaces the chosen one', async () => {
  const view = await show('one.m4a');
  expect(screen(view)).toContain('one.m4a');
  await drop(view, 'two.m4a');
  expect(screen(view)).toContain('two.m4a');
  expect(screen(view)).not.toContain('one.m4a');
});

test('the same file can be dropped again after it failed', async () => {
  isValid = false;
  const view = await show('one.m4a');
  expect(screen(view)).toContain('Unsupported codec');
  await click(view, 'Try again');
  isValid = true;
  await drop(view, 'one.m4a');
  expect(screen(view)).toContain('one.m4a');
});

test('a file dropped during an import does not disturb it', async () => {
  const view = await show('one.m4a');
  await click(view, 'Import');
  await emit('import-progress', { stage: 'vad', progress_percentage: 37, message: 'Looking for speech' });
  await drop(view, 'two.m4a');
  expect(checked()).toBe(1);
  expect(info).toHaveBeenCalledTimes(1);
  expect(screen(view)).toContain('Looking for speech');
});

test('a file without speech becomes a meeting, and the user is told', async () => {
  const view = await show('one.m4a');
  await click(view, 'Import');
  await emit('import-complete', { meeting_id: 'meeting-1', title: 'one', segments_count: 0, duration_seconds: 65 });
  expect(warning.mock.calls[0][0]).toContain('No speech');
  expect(push).toHaveBeenCalledWith('/meeting-details?id=meeting-1');
  // It cannot be imported twice while the meeting opens
  expect(view.root.findAll((node) => node.type === 'button' && node.props.children === 'Import')).toHaveLength(0);
});
