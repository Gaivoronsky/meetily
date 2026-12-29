import React from 'react';
import { afterAll, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const originalCore = { ...await import('@tauri-apps/api/core') };
const originalEvent = { ...await import('@tauri-apps/api/event') };
const originalDialog = { ...await import('../../src/components/ui/dialog') };
const originalConfig = { ...await import('../../src/contexts/ConfigContext') };
afterAll(() => {
  mock.module('@tauri-apps/api/core', () => originalCore);
  mock.module('@tauri-apps/api/event', () => originalEvent);
  mock.module('../../src/components/ui/dialog', () => originalDialog);
  mock.module('../../src/contexts/ConfigContext', () => originalConfig);
});

let isCall = true;
const invoke = mock(async (command: string, _args?: Record<string, unknown>): Promise<unknown> => {
  if (command === 'has_separate_tracks') return isCall;
  return command.endsWith('_get_available_models') ? [] : null;
});
const Pass = ({ children }: { children?: React.ReactNode }) => <>{children}</>;
mock.module('@tauri-apps/api/core', () => ({ ...originalCore, invoke }));
mock.module('@tauri-apps/api/event', () => ({ ...originalEvent, listen: async () => () => {} }));
// The real dialog needs a browser to open
mock.module('../../src/components/ui/dialog', () => ({
  ...originalDialog,
  Dialog: ({ open, children }: { open: boolean; children: React.ReactNode }) => (open ? <>{children}</> : null),
  DialogContent: Pass, DialogHeader: Pass, DialogTitle: Pass, DialogDescription: Pass, DialogFooter: Pass,
}));
const transcriptModelConfig = { provider: 'parakeet', model: 'v3' };
mock.module('../../src/contexts/ConfigContext', () => ({
  ...originalConfig, useConfig: () => ({ selectedLanguage: 'auto', transcriptModelConfig }),
}));
const { RetranscribeDialog } = await import('../../src/components/MeetingDetails/RetranscribeDialog');

async function show(withSpeakers = true): Promise<ReactTestRenderer> {
  let view!: ReactTestRenderer;
  await act(async () => {
    view = create(<RetranscribeDialog open onOpenChange={() => {}} meetingId="m" meetingFolderPath="/meetings/m" withSpeakers={withSpeakers} />);
  });
  return view;
}
const alone = (view: ReactTestRenderer) => view.root.findAll((node) => node.props.id === 'user-alone' && node.props.onCheckedChange)[0];
async function started(view: ReactTestRenderer): Promise<Record<string, unknown>> {
  await act(async () => { view.root.find((node) => node.type === 'button' && node.props.children === 'Start').props.onClick(); });
  return invoke.mock.calls.find(([command]) => command === 'start_retranscription_command')![1]!;
}
beforeEach(() => {
  isCall = true;
  invoke.mockClear();
});

test('in a call the microphone is the user, unless somebody else was in the room', async () => {
  const view = await show();
  expect(invoke.mock.calls).toContainEqual(['has_separate_tracks', { meetingFolderPath: '/meetings/m' }]);
  expect(alone(view).props.checked).toBe(true);
  expect(await started(view)).toMatchObject({ identifySpeakers: true, isUserAlone: true });

  invoke.mockClear();
  const other = await show();
  await act(async () => { alone(other).props.onCheckedChange(false); });
  expect(await started(other)).toMatchObject({ identifySpeakers: true, isUserAlone: false });
});

test('the question is only there if the recording can answer it', async () => {
  expect(alone(await show(false))).toBeUndefined();
  isCall = false;
  expect(alone(await show())).toBeUndefined();
});
