import React from 'react';
import { afterAll, afterEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
const originals = await Promise.all(['sonner', '@tauri-apps/api/core', '@tauri-apps/api/path', '@tauri-apps/api/event', '../../src/contexts/RecordingStateContext', '../../src/components/ui/tooltip', '../../src/components/ConfirmationModel/confirmation-modal'].map(async path =>
  [path, { ...await import(path) }] as const));
afterAll(() => { for (const [path, exports] of originals) mock.module(path, () => exports); });


let outcome = 'stopped';
let globalStopping = false;
let recording: { isPaused: boolean; activeDuration: number; isActive?: boolean } = { isPaused: false, activeDuration: 0 };
type Listener = (event: { payload: unknown }) => void;
const listeners = new Map<Listener, string>();
const showError = mock((_title: string, _options?: unknown) => {});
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
mock.module('sonner', () => ({ toast: { error: showError } }));
mock.module('@tauri-apps/api/core', () => ({ invoke }));
mock.module('@tauri-apps/api/path', () => ({ appDataDir: async () => '/tmp' }));
mock.module('@tauri-apps/api/event', () => ({
  listen: async (event: string, handler: Listener) => {
    listeners.set(handler, event);
    return () => { listeners.delete(handler); };
  },
}));
mock.module('../../src/contexts/RecordingStateContext', () => ({
  useRecordingState: () => ({ ...recording, isStartingRecording: false, isStopping: globalStopping }),
}));
const Container = ({ children }: any) => <div>{children}</div>;
mock.module('../../src/components/ConfirmationModel/confirmation-modal', () => ({
  ConfirmationModal: ({ isOpen, title, action, onConfirm }: any) => (isOpen ? <div>{title}<button aria-label="Confirm" onClick={onConfirm}>{action}</button></div> : null),
}));
mock.module('../../src/components/ui/tooltip', () => ({
  Tooltip: Container, TooltipTrigger: Container, TooltipContent: Container, TooltipProvider: Container,
}));
const { RecordingControls } = await import('../../src/components/RecordingControls');
const { useModalState } = await import('../../src/hooks/useModalState');
let renderer: ReactTestRenderer | undefined;
/** By its name for a screen reader */
const button = (name: string) => renderer!.root.findAllByType('button').find(({ props }) => props['aria-label'] === name)!;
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
      button('Stop recording').props.onClick();
    });
    if (result === 'stopped') expect(postprocess).toHaveBeenCalledWith(true);
    else expect(postprocess).not.toHaveBeenCalled();
    expect(initiate).toHaveBeenCalledTimes(result === 'stopped' ? 1 : 0);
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
    await act(async () => { button('Stop recording').props.onClick(); });
    if (result === 'pending') {
      expect(postprocess).not.toHaveBeenCalled();
      // Until the answer nothing else can be asked for
      for (const name of ['Discard recording', 'Pause recording', 'Stop recording']) expect(button(name).props.disabled).toBe(true);
      expect(releaseStop).toBeDefined();
      await act(async () => releaseStop!());
      expect(postprocess).toHaveBeenCalledWith(true);
    } else expect(postprocess).toHaveBeenCalledWith(false);
    await act(async () => renderer!.unmount());
    renderer = undefined;
  }
});

for (const message of [
  'Your saved audio selection needs updating. Choose a device in Settings > Sound.',
  'Your saved microphone selection needs updating. Choose a device in Settings > Sound.',
  'Your saved system-audio selection needs updating. Choose a device in Settings > Sound.',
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
  const error = 'Failed to start recording: Stream configuration is not supported';
  const look = async (onStart: () => void, known?: string) => {
    await act(async () => {
      renderer = create(<RecordingControls isRecording={false} onRecordingStop={() => {}} onRecordingStart={onStart} error={known} isRecordingDisabled={false} />);
    });
    await act(async () => { renderer!.root.findAllByType('button')[0].props.onClick(); });
    return JSON.stringify(renderer!.toJSON());
  };
  // By the button, and from the menu bar
  for (const shown of [await look(() => { throw error; }), await look(() => {}, error)]) {
    for (const text of ['Could not start the recording', 'Stream configuration is not supported.']) expect(shown).toContain(text);
    expect(shown).not.toContain('Failed to');
  }
});

test('nothing is left to press while the recording ends, also after a losing Stop', async () => {
  outcome = 'already_stopping';
  globalStopping = false;
  const postprocess = mock(() => {});
  const props = { isRecording: true, onRecordingStop: postprocess,
    onRecordingStart: () => {}, isRecordingDisabled: false };
  await act(async () => { renderer = create(<RecordingControls {...props} />); });
  await act(async () => { button('Stop recording').props.onClick(); });
  globalStopping = true;
  await act(async () => { renderer!.update(<RecordingControls {...props} />); });
  // The veil or the page tells what goes on
  expect(renderer!.toJSON()).toBeNull();
  expect(postprocess).not.toHaveBeenCalled();
  globalStopping = false;
});

test('a recording offers to pause, and a paused one to resume', async () => {
  const props = { isRecording: true, onRecordingStop() {}, onRecordingStart() {}, isRecordingDisabled: false };
  await act(async () => { renderer = create(<RecordingControls {...props} />); });
  invoke.mockClear();
  await act(async () => { button('Pause recording').props.onClick(); });
  recording = { isPaused: true, activeDuration: 7530 };
  await act(async () => { renderer!.update(<RecordingControls {...props} />); });
  expect(button('Pause recording')).toBeUndefined();
  expect(button('Stop recording').props.disabled).toBe(false);
  await act(async () => { button('Resume recording').props.onClick(); });
  expect(invoke.mock.calls.map(([command]) => command)).toEqual(['pause_recording', 'resume_recording']);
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
    renderer = create(<RecordingControls isRecording={false} error="Restart Tandem." onDismissError={dismiss}
      onRecordingStop={() => {}} onRecordingStart={() => {}} isRecordingDisabled={false} />);
  });
  expect(JSON.stringify(renderer!.toJSON())).toContain('Restart Tandem.');
  await act(async () => { renderer!.root.findAllByType('button').find(({ props }) => props['aria-label'] === 'Close alert')!.props.onClick(); });
  expect(dismiss).toHaveBeenCalledTimes(1);
});

test('a phrase that cannot be transcribed is told, and the recording goes on', async () => {
  const stop = mock(() => {});
  // Both are on Home
  function Page() {
    useModalState();
    return <RecordingControls isRecording onRecordingStop={stop} onRecordingStart={() => {}} isRecordingDisabled={false} />;
  }
  const fail = async () => {
    showError.mockClear();
    const payload = { error: 'x', userMessage: 'Not enough memory', actionable: false, phase: 'active' };
    await act(async () => { listeners.forEach((event, listener) => { if (event === 'transcription-error') listener({ payload }); }); });
    return showError.mock.calls;
  };
  const told = (description: string): [string, unknown][] => [['Could not transcribe a phrase', expect.objectContaining({ description })]];
  recording = { isPaused: false, activeDuration: 40, isActive: true };
  await act(async () => { renderer = create(<Page />); });
  expect(await fail()).toEqual(told('Not enough memory. The recording goes on.'));
  // Rust still records. Told that it has stopped, the window would show the veil and no way to stop it
  expect(stop).not.toHaveBeenCalled();
  expect(button('Stop recording').props.disabled).toBe(false);

  // Phrases are still waiting when the user has paused or stopped it
  for (const [isActive, isStopping] of [[false, false], [true, true]]) {
    recording = { ...recording, isActive };
    globalStopping = isStopping;
    await act(async () => { renderer!.update(<Page />); });
    expect(await fail()).toEqual(told('Not enough memory.'));
  }
  globalStopping = false;
  recording = { isPaused: false, activeDuration: 0 };
});
