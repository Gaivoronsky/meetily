import React from 'react';
import { afterAll, afterEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
const originals = await Promise.all(['@tauri-apps/api/core', '@tauri-apps/api/path', '@tauri-apps/api/event', '../../src/contexts/RecordingStateContext', '../../src/lib/analytics', '../../src/components/ui/tooltip', '../../src/components/ConfirmationModel/confirmation-modal'].map(async path =>
  [path, { ...await import(path) }] as const));
afterAll(() => { for (const [path, exports] of originals) mock.module(path, () => exports); });


let outcome = 'stopped';
let globalStopping = false;
let recording = { isPaused: false, activeDuration: 0 };
const listeners = new Map<string, (event: { payload: unknown }) => void>();
let releaseStop: (() => void) | undefined;
const invoke = mock(async (command: string) => {
  if (command !== 'stop_recording') return true;
  if (outcome === 'pending') {
    await new Promise<void>(resolve => { releaseStop = resolve; });
    return 'stopped';
  }
  if (outcome === 'failure') throw new Error('Save failed');
  return outcome;
});
mock.module('@tauri-apps/api/core', () => ({ invoke }));
mock.module('@tauri-apps/api/path', () => ({ appDataDir: async () => '/tmp' }));
mock.module('@tauri-apps/api/event', () => ({
  listen: async (event: string, handler: (event: { payload: unknown }) => void) => {
    listeners.set(event, handler);
    return () => {};
  },
}));
mock.module('../../src/contexts/RecordingStateContext', () => ({
  useRecordingState: () => ({ ...recording, isStartingRecording: false, isStopping: globalStopping }),
}));
mock.module('../../src/lib/analytics', () => ({ default: {
  trackButtonClick: () => {}, trackTranscriptionSuccess: () => {}, trackTranscriptionError: () => {},
} }));
const Container = ({ children }: any) => <div>{children}</div>;
mock.module('../../src/components/ConfirmationModel/confirmation-modal', () => ({
  ConfirmationModal: ({ isOpen, title, action, onConfirm }: any) => (isOpen ? <div>{title}<button aria-label="Confirm" onClick={onConfirm}>{action}</button></div> : null),
}));
mock.module('../../src/components/ui/tooltip', () => ({
  Tooltip: Container, TooltipTrigger: Container, TooltipContent: Container, TooltipProvider: Container,
}));
const { RecordingControls } = await import('../../src/components/RecordingControls');
let renderer: ReactTestRenderer | undefined;
/** By its text or its name for a screen reader */
const button = (name: string) => renderer!.root.findAllByType('button').find(({ props }) => (
  props['aria-label'] === name || [props.children].flat().some((child) => typeof child === 'string' && child.trim() === name)
))!;
afterEach(async () => { if (renderer) await act(async () => renderer!.unmount()); });

for (const result of ['stopped', 'already_stopping', 'not_active']) {
  test(`Stop outcome ${result} only processes the owning shutdown`, async () => {
    outcome = result;
    const postprocess = mock(() => {});
    const initiate = mock(() => {});
    await act(async () => {
      renderer = create(<RecordingControls isRecording onRecordingStop={postprocess}
        onRecordingStart={() => {}}
        isRecordingDisabled={false} onStopInitiated={initiate} />);
    });
    await act(async () => {
      button('Stop').props.onClick();
    });
    if (result === 'stopped') expect(postprocess).toHaveBeenCalledWith(true);
    else expect(postprocess).not.toHaveBeenCalled();
    expect(initiate).toHaveBeenCalledTimes(result === 'stopped' ? 1 : 0);
    expect(JSON.stringify(renderer!.toJSON())).not.toContain('Processing recording...');
  });
}

test('owner completion waits for the native stop and preserves errors', async () => {
  for (const result of ['pending', 'failure']) {
    outcome = result;
    releaseStop = undefined;
    const postprocess = mock(() => {});
    await act(async () => {
      renderer = create(<RecordingControls isRecording onRecordingStop={postprocess}
        onRecordingStart={() => {}}
        isRecordingDisabled={false} />);
    });
    await act(async () => { button('Stop').props.onClick(); });
    if (result === 'pending') {
      expect(postprocess).not.toHaveBeenCalled();
      expect(releaseStop).toBeDefined();
      await act(async () => releaseStop!());
      expect(postprocess).toHaveBeenCalledWith(true);
    } else expect(postprocess).toHaveBeenCalledWith(false);
    await act(async () => renderer!.unmount());
    renderer = undefined;
  }
});

for (const message of [
  'Your saved audio selection needs updating. Choose a device in Recording Settings.',
  'Your saved microphone selection needs updating. Choose a device in Recording Settings.',
  'Your saved system-audio selection needs updating. Choose a device in Recording Settings.',
]) {
  test(`Start preserves migration repair guidance: ${message}`, async () => {
    await act(async () => {
      renderer = create(<RecordingControls isRecording={false} onRecordingStop={() => {}}
        onRecordingStart={() => { throw new Error(message); }}
        isRecordingDisabled={false} />);
    });
    await act(async () => { renderer!.root.findAllByType('button')[0].props.onClick(); });
    expect(JSON.stringify(renderer!.toJSON())).toContain(message);
  });
}

test('an unknown error of Start is shown with its reason', async () => {
  await act(async () => {
    renderer = create(<RecordingControls isRecording={false} onRecordingStop={() => {}}
      onRecordingStart={() => { throw 'Stream configuration is not supported'; }}
      isRecordingDisabled={false} />);
  });
  await act(async () => { renderer!.root.findAllByType('button')[0].props.onClick(); });
  const shown = JSON.stringify(renderer!.toJSON());
  for (const text of ['The recording did not start', 'Stream configuration is not supported']) expect(shown).toContain(text);
});

test('global stopping keeps the processing indicator after a losing Stop', async () => {
  outcome = 'already_stopping';
  globalStopping = false;
  const postprocess = mock(() => {});
  const props = { isRecording: true, onRecordingStop: postprocess,
    onRecordingStart: () => {}, isRecordingDisabled: false };
  await act(async () => { renderer = create(<RecordingControls {...props} />); });
  await act(async () => { button('Stop').props.onClick(); });
  globalStopping = true;
  await act(async () => { renderer!.update(<RecordingControls {...props} />); });
  expect(JSON.stringify(renderer!.toJSON())).toContain('Processing recording...');
  expect(postprocess).not.toHaveBeenCalled();
  globalStopping = false;
});

test('a paused recording shows its hours, says so and offers to resume', async () => {
  recording = { isPaused: true, activeDuration: 7530 };
  await act(async () => {
    renderer = create(<RecordingControls isRecording microphone="AirPods Pro" onRecordingStop={() => {}}
      onRecordingStart={() => {}} isRecordingDisabled={false} />);
  });
  const shown = JSON.stringify(renderer!.toJSON());
  for (const text of ['2:05:30', 'Paused', 'Resume', 'Stop', 'AirPods Pro']) expect(shown).toContain(text);
  invoke.mockClear();
  await act(async () => { button('Resume').props.onClick(); });
  expect(invoke.mock.calls.map(([command]) => command)).toEqual(['resume_recording']);
  recording = { isPaused: false, activeDuration: 0 };
});

test('a recording of a few seconds is discarded at once, a longer one after a question', async () => {
  const commands = () => invoke.mock.calls.map(([command]) => command).filter((command) => command === 'cancel_recording');
  const show = (activeDuration: number, isRecording = true) => {
    recording = { isPaused: false, activeDuration };
    return <RecordingControls isRecording={isRecording} onRecordingStop={() => {}} onRecordingStart={() => {}} isRecordingDisabled={false} />;
  };
  invoke.mockClear();
  await act(async () => { renderer = create(show(12)); });
  await act(async () => { button('Discard recording').props.onClick(); });
  expect(commands()).toHaveLength(1);

  await act(async () => { renderer!.update(show(31)); });
  await act(async () => { button('Discard recording').props.onClick(); });
  expect(commands()).toHaveLength(1);
  expect(JSON.stringify(renderer!.toJSON())).toContain('Discard this recording?');
  // It was stopped somewhere else: the next recording does not begin with the question
  await act(async () => { renderer!.update(show(0, false)); });
  await act(async () => { renderer!.update(show(40)); });
  expect(JSON.stringify(renderer!.toJSON())).not.toContain('Discard this recording?');
  await act(async () => { button('Discard recording').props.onClick(); });
  await act(async () => { button('Confirm').props.onClick(); });
  expect(commands()).toHaveLength(2);
  expect(JSON.stringify(renderer!.toJSON())).not.toContain('Discard this recording?');
  recording = { isPaused: false, activeDuration: 0 };
});

test('a start is visible and cannot be repeated until it ends', async () => {
  const { promise, resolve: finishStart } = Promise.withResolvers<void>();
  const start = mock(() => promise);
  await act(async () => {
    renderer = create(<RecordingControls isRecording={false} onRecordingStop={() => {}}
      onRecordingStart={start} isRecordingDisabled={false} />);
  });
  const button = () => renderer!.root.findAllByType('button')[0];
  await act(async () => { button().props.onClick(); });
  expect(button().props.disabled).toBe(true);
  expect(JSON.stringify(renderer!.toJSON())).toContain('Starting...');
  await act(async () => { button().props.onClick(); });
  expect(start).toHaveBeenCalledTimes(1);
  await act(async () => finishStart());
  expect(button().props.disabled).toBe(false);
});

test('the reason of a failed recording stays until it is closed', async () => {
  const dismiss = mock(() => {});
  await act(async () => {
    renderer = create(<RecordingControls isRecording={false} error="Restart Meetily." onDismissError={dismiss}
      onRecordingStop={() => {}} onRecordingStart={() => {}} isRecordingDisabled={false} />);
  });
  expect(JSON.stringify(renderer!.toJSON())).toContain('Restart Meetily.');
  await act(async () => { renderer!.root.findAllByType('button').find(({ props }) => props['aria-label'] === 'Close alert')!.props.onClick(); });
  expect(dismiss).toHaveBeenCalledTimes(1);
});

test('only an error of a running transcription ends the recording, with the newest handler', async () => {
  const [first, newest] = [mock(() => {}), mock(() => {})];
  const props = { isRecording: true, onRecordingStart: () => {}, isRecordingDisabled: false };
  await act(async () => { renderer = create(<RecordingControls {...props} onRecordingStop={first} />); });
  await act(async () => { renderer!.update(<RecordingControls {...props} onRecordingStop={newest} />); });
  const fail = (phase: string) => act(async () => {
    listeners.get('transcription-error')!({ payload: { error: 'x', userMessage: 'x', actionable: false, phase } });
  });
  await fail('startup');
  expect(newest).not.toHaveBeenCalled();
  await fail('active');
  expect(newest).toHaveBeenCalledWith(false);
  expect(first).not.toHaveBeenCalled();
});
