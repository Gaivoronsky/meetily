import { afterAll, afterEach, beforeEach, describe, expect, mock, test } from 'bun:test';
import { useEffect, useState } from 'react';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
import { parseSummaryContent } from '../../src/lib/summary-content';
import type { ModelConfig } from '../../src/components/ModelSettingsModal';
import type { MeetingSummary, SummaryProcessResponse } from '../../src/types';

// Bun shares module mocks between test files; restore application modules after this suite.
const originalPreferences = { ...await import('../../src/lib/summary-language-preferences') };
const originalToast = { ...await import('sonner') };
const originalRecordingState = { ...await import('../../src/contexts/RecordingStateContext') };
afterAll(() => {
  mock.module('../../src/lib/summary-language-preferences', () => originalPreferences);
  mock.module('sonner', () => originalToast);
  mock.module('../../src/contexts/RecordingStateContext', () => originalRecordingState);
});

mock.module('next/navigation', () => ({ usePathname: () => '/meeting-details', useRouter: () => ({}) }));
mock.module('../../src/contexts/RecordingStateContext', () => ({
  ...originalRecordingState, useRecordingState: () => ({ isRecording: false }),
}));
const notify = mock((): number | undefined => undefined);
const dismiss = mock((_id: number) => {});
mock.module('sonner', () => ({ toast: { info: notify, error: notify, success: notify, warning: notify, dismiss } }));
let startProcess: () => Promise<{ process_id: string }>;
let getSummary: (meetingId: string) => Promise<SummaryProcessResponse>;
let transcripts: Array<Record<string, unknown>> | null;
let notes: string;
/** Ollama answers then */
let lookAtModel: Promise<void> | undefined;
const invoke = mock(async (command: string, args?: Record<string, unknown>): Promise<unknown> => {
  if (command === 'api_get_meetings') return [];
  if (command === 'doodle_sync') return null;
  if (command === 'api_get_summary') return getSummary(args!.meetingId as string);
  if (command === 'api_get_meeting_transcripts') {
    if (!transcripts) throw new Error('Database is locked');
    return { transcripts, total_count: transcripts.length };
  }
  if (command === 'get_meeting_notes') return notes;
  if (command === 'get_meeting_speakers') return [{ key: 'spk_0', name: 'Anna', seconds: 5 }];
  // A question is no name, and no model gets it
  if (command === 'get_voice_answers') return [{ speaker_key: 'spk_1', person_id: 'martha', name: 'Martha', state: 'ask' }];
  if (command === 'get_ollama_models') { await lookAtModel; return [{ name: 'test' }]; }
  if (command === 'builtin_ai_is_model_ready') return false;
  if (command === 'api_process_transcript') return startProcess();
  if (command === 'api_cancel_summary') return { cancelled: true };
  throw new Error(`Unexpected command: ${command}`);
});
mock.module('@tauri-apps/api/core', () => ({ invoke }));
mock.module('../../src/lib/summary-language-preferences', () => ({
  readCachedDetectedSummaryLanguage: async () => null,
  detectAndCacheSummaryLanguage: async () => ({ language: 'en' }),
  readMeetingSummaryLanguage: async () => ({ language: 'en', storage: 'metadata' }),
}));
const { SidebarProvider, useSidebar } = await import('../../src/components/Sidebar/SidebarProvider');
const { useSummaryGeneration } = await import('../../src/hooks/meeting-details/useSummaryGeneration');

const response = (overrides: Partial<SummaryProcessResponse> = {}): SummaryProcessResponse => ({
  meeting_id: 'meeting-a', status: 'pending', start: 'attempt-a', end: null,
  data: null, error: null, meetingName: 'Meeting A', ...overrides,
});
let isSummaryShown = false;
let isVeiled = false;
const onShowSummary = mock(() => {});
let onOpenModelSettings: (() => void) | undefined;
let modelConfig: ModelConfig;
let state: ReturnType<typeof useSummaryGeneration>;
function Status({ initialSummary, meetingId = 'meeting-a' }: {
  initialSummary: SummaryProcessResponse; meetingId?: string;
}) {
  const [summary, setAiSummary] = useState<MeetingSummary | null>(() => parseSummaryContent(initialSummary.data));
  const [title, updateMeetingTitle] = useState('Original title');
  state = useSummaryGeneration({
    meeting: { id: meetingId },
    transcripts: [], modelConfig, onOpenModelSettings,
    isModelConfigLoading: false, selectedTemplate: 'daily_standup',
    setAiSummary, updateMeetingTitle, initialSummary, isSummaryShown, isVeiled, onShowSummary,
  });
  return <output>{state.summaryStatus}:{state.summaryError}:{title}:{JSON.stringify(summary)}</output>;
}

let renderer: ReactTestRenderer;
const timers = new Map<number, () => Promise<void>>();
let nextTimer = 0;
const realSetInterval = globalThis.setInterval;
const realClearInterval = globalThis.clearInterval;
const originalDocument = Object.getOwnPropertyDescriptor(globalThis, 'document');
beforeEach(() => {
  Object.defineProperty(globalThis, 'document', {
    configurable: true,
    value: Object.assign(new EventTarget(), { visibilityState: 'visible' }),
  });
  renderer = undefined as unknown as ReactTestRenderer;
  [isSummaryShown, isVeiled, onOpenModelSettings] = [false, false, undefined];
  modelConfig = { provider: 'ollama', model: 'test', whisperModel: 'base' };
  onShowSummary.mockClear();
  timers.clear(); notify.mockClear(); invoke.mockClear();
  getSummary = async () => response();
  startProcess = async () => ({ process_id: 'attempt-a' });
  transcripts = [{ text: 'Meeting transcript', timestamp: '00:00' }];
  notes = '';
  globalThis.setInterval = ((callback: () => Promise<void>) => {
    const id = ++nextTimer; timers.set(id, callback); return id;
  }) as typeof setInterval;
  globalThis.clearInterval = ((id: number) => { timers.delete(id); }) as typeof clearInterval;
});
afterEach(async () => {
  if (renderer) await act(async () => renderer.unmount());
  globalThis.setInterval = realSetInterval;
  globalThis.clearInterval = realClearInterval;
  if (originalDocument) Object.defineProperty(globalThis, 'document', originalDocument);
  else Reflect.deleteProperty(globalThis, 'document');
});
async function show(initialSummary: SummaryProcessResponse | null, meetingId = 'meeting-a') {
  await act(async () => {
    const view = <SidebarProvider>{initialSummary && <Status key={meetingId} initialSummary={initialSummary} meetingId={meetingId} />}</SidebarProvider>;
    if (renderer) renderer.update(view); else renderer = create(view);
  });
}
const text = () => JSON.stringify(renderer.toJSON());
async function tick() {
  await act(async () => { for (const callback of [...timers.values()]) callback(); });
}

describe('speakers in the summary request', () => {
  test('the summary model sees who said what', async () => {
    transcripts = [
      { text: 'Shall we begin?', timestamp: '', audio_start_time: 1, speaker: 'spk_0' },
      { text: 'Yes.', timestamp: '', audio_start_time: 62, speaker: 'spk_1' },
      { text: '(noise)', timestamp: '', audio_start_time: 70 },
    ];
    await show(response({ status: 'completed' }));
    await act(async () => { await state.handleGenerateSummary(''); });
    const request = invoke.mock.calls.find(([command]) => command === 'api_process_transcript');
    expect(request?.[1]?.text).toBe(
      '[00:01] Anna: Shall we begin?\n[01:02] Speaker 2: Yes.\n[01:10] (noise)'
    );
  });
});

describe('a meeting without a transcript', () => {
  const requests = () => invoke.mock.calls.filter(([command]) => command === 'api_process_transcript');

  test('gets a summary of the notes, which the backend adds', async () => {
    transcripts = [];
    notes = 'Budget: ask Anna';
    await show(response({ status: 'idle', start: null }));
    await act(async () => { await state.handleGenerateSummary('A sales call'); });
    expect(requests()[0][1]).toMatchObject({ text: '', customPrompt: 'A sales call' });
    expect(state.summaryStatus).toBe('processing');
  });

  test.each([['has no notes either', [], 'no notes'], ['could not be read', null, 'could not be loaded']] as const)('gets none if it %s', async (_case, stored, message) => {
    transcripts = stored && [...stored];
    notes = stored ? ' ' : 'Budget: ask Anna';
    await show(response({ status: 'idle', start: null }));
    await act(async () => { await state.handleGenerateSummary(''); });
    expect(requests()).toEqual([]);
    expect(state.summaryError).toContain(message);
  });
});

describe('a meeting that was continued after its summary', () => {
  test('keeps the old summary if somebody begins to change it while the model is checked', async () => {
    await show(response({ status: 'completed', data: { markdown: 'First part' }, first_part_only: { template_id: null, may_be_edited: false } }));
    let isChecked = false;
    await act(async () => {
      await state.handleGenerateSummary('', true, () => {
        isChecked = invoke.mock.calls.some(([command]) => command === 'get_ollama_models');
        return false;
      });
    });
    expect(isChecked).toBe(true);
    expect(invoke.mock.calls.map(([command]) => command)).not.toContain('api_process_transcript');
    expect(state.summaryStatus).toBe('completed');
  });

  test('is marked until a new summary is there, and only a request for that keeps the title', async () => {
    const old = response({ status: 'completed', data: { markdown: 'First part' }, first_part_only: { template_id: null, may_be_edited: true } });
    await show(old);
    expect(state.isFirstPartOnly).toBe(true);
    await act(async () => { await state.handleGenerateSummary('', true); });
    expect(invoke.mock.calls.find(([command]) => command === 'api_process_transcript')?.[1]?.keepTitle).toBe(true);
    getSummary = async () => ({ ...old, status: 'failed', error: 'Model unavailable' });
    await tick();
    expect([state.isFirstPartOnly, state.summaryStatus]).toEqual([true, 'error']);

    invoke.mockClear();
    await act(async () => { await state.handleGenerateSummary(''); });
    expect(invoke.mock.calls.find(([command]) => command === 'api_process_transcript')?.[1]?.keepTitle).toBe(false);
    getSummary = async () => ({ ...old, data: { markdown: 'Both parts' }, first_part_only: null });
    await tick();
    expect(state.isFirstPartOnly).toBe(false);
    expect(text()).toContain('Both parts');
  });
});

describe('the start of a summary', () => {
  const requests = () => invoke.mock.calls.filter(([command]) => command === 'api_process_transcript').length;
  /** As far as the question to Ollama, which answers later */
  const begin = async () => {
    let answer!: () => void;
    lookAtModel = new Promise((done) => { answer = done; });
    await show(response({ status: 'idle', start: null }));
    await act(async () => { void state.handleGenerateSummary(''); });
    expect([state.isStarting, state.summaryStatus, requests()]).toEqual([true, 'idle', 0]);
    return () => act(async () => { answer(); lookAtModel = undefined; });
  };

  test('is known until the summary has a status', async () => {
    const answer = await begin();
    await answer();
    expect([state.isStarting, state.summaryStatus, requests()]).toEqual([false, 'processing', 1]);
  });

  test('can be stopped, and nothing is sent then', async () => {
    const answer = await begin();
    await act(async () => { await state.handleStopGeneration(); });
    expect(state.isStarting).toBe(false);
    await answer();
    expect([state.isStarting, state.summaryStatus, requests()]).toEqual([false, 'idle', 0]);
  });

  test('sends one request if it is begun twice', async () => {
    const answer = await begin();
    await act(async () => { void state.handleGenerateSummary(''); });
    await answer();
    expect([state.summaryStatus, requests()]).toEqual(['processing', 1]);
  });

  test('opens the settings of a model that cannot be used, and a message says why, unless the page has a button for that', async () => {
    modelConfig = { provider: 'builtin-ai', model: 'small', whisperModel: 'base' };
    isSummaryShown = true;
    const open = mock(() => {});
    for (const offers of [true, false]) {
      onOpenModelSettings = offers ? undefined : open;
      await show(response({ status: 'idle', start: null }));
      await act(async () => { await state.handleGenerateSummary(''); });
      expect([state.isStarting, state.summaryError]).toEqual([false, expect.stringContaining('cannot be used')]);
      expect([open.mock.calls.length, notify.mock.calls.length]).toEqual(offers ? [0, 0] : [1, 1]);
    }
  });
});

describe('the end of a generation', () => {
  test.each([true, false])('is told in a message that opens it, only if the summary is not on the screen: shown=%s', async (shown) => {
    isSummaryShown = true;
    await show(response());
    // It was closed while the model was writing
    isSummaryShown = shown;
    await show(response());
    getSummary = async () => response({ status: 'completed', data: { markdown: 'Finished summary' } });
    await tick();
    expect(text()).toContain('Finished summary');
    expect(notify.mock.calls as unknown[][]).toEqual(shown ? [] : [['The summary is ready', { action: { label: 'Show', onClick: expect.any(Function) } }]]);
    if (shown) return;
    (notify.mock.calls as any)[0][1].action.onClick();
    expect(onShowSummary).toHaveBeenCalledTimes(1);
  });
  test('its button is there also with something else to say, and goes with the page', async () => {
    await show(response());
    notify.mockImplementationOnce(() => 7);
    getSummary = async () => response({ status: 'completed', data: { markdown: 'Finished summary', reasoning_stripped: true } });
    await tick();
    expect(notify.mock.calls as unknown[][]).toEqual([['The reasoning of the model was removed from the summary', { action: { label: 'Show', onClick: expect.any(Function) } }]]);
    dismiss.mockClear();
    await act(async () => renderer.unmount());
    renderer = undefined as unknown as ReactTestRenderer;
    expect(dismiss.mock.calls).toEqual([[7]]);
  });
});

describe('a generation that ends below the light', () => {
  const end = async (data: object = {}) => {
    isVeiled = true;
    await show(response());
    getSummary = async () => response({ status: 'completed', data: { markdown: 'Finished summary', ...data } });
    await tick();
    expect(text()).toContain('Finished summary');
    expect(notify).not.toHaveBeenCalled();
  };
  const withButton = { action: { label: 'Show', onClick: expect.any(Function) } };

  test('is not told if the page comes out of it with the summary', async () => {
    await end();
    await act(async () => { state.tellEnd(true); });
    expect(notify).not.toHaveBeenCalled();
  });

  test('is told once if the page is there without it', async () => {
    await end();
    await act(async () => { state.tellEnd(false); });
    await act(async () => { state.tellEnd(false); });
    expect(notify.mock.calls as unknown[][]).toEqual([['The summary is ready', withButton]]);
  });

  test('is told with what the summary itself does not say, also beside the open summary', async () => {
    await end({ reasoning_stripped: true });
    await act(async () => { state.tellEnd(true); });
    expect(notify.mock.calls as unknown[][]).toEqual([['The reasoning of the model was removed from the summary', {}]]);
  });

  test('does not hide that the summary could not be written', async () => {
    isVeiled = true;
    await show(response());
    getSummary = async () => response({ status: 'failed', error: 'Model unavailable' });
    await tick();
    expect(notify.mock.calls as unknown[][]).toEqual([['Could not write the summary', expect.objectContaining({ description: 'Model unavailable' })]]);
  });
});

describe('summary state restored when returning to a meeting', () => {
  test('repeated recovery read failures end regeneration and retain visible notes', async () => {
    await show(response({ data: { markdown: 'Previous summary' } }));
    getSummary = async () => { throw new Error('Database unavailable'); };
    await tick();
    expect(state.summaryStatus).toBe('error');
    expect(state.summaryError).toContain('Database unavailable');
    expect(text()).toContain('Previous summary');
    expect(timers.size).toBe(0);
  });

  test('failed cancellation recovery ends loading without discarding visible notes', async () => {
    await show(response({ data: { markdown: 'Previous summary' } }));
    let reads = 0;
    getSummary = async () => {
      if (++reads === 1) return response({ status: 'cancelled' });
      throw new Error('Database unavailable');
    };
    await tick();
    expect(state.summaryStatus).toBe('error');
    expect(text()).toContain('Previous summary');
    expect(timers.size).toBe(0);
  });

  test.each(['read', 'callback'])('polling stops when %s fails and its error callback also rejects', async (failure) => {
    function RejectingConsumer() {
      const { startSummaryPolling } = useSidebar();
      useEffect(() => {
        startSummaryPolling('meeting-a', 'attempt-a', async () => {
          throw new Error('Consumer failed');
        });
      }, [startSummaryPolling]);
      return null;
    }
    await act(async () => {
      renderer = create(<SidebarProvider><RejectingConsumer /></SidebarProvider>);
    });
    getSummary = async () => {
      if (failure === 'read') throw new Error('Database unavailable');
      return response({ status: 'completed', data: { markdown: 'Finished summary' } });
    };
    await tick();
    expect(timers.size).toBe(0);
  });

  test('resumes pending generation after leaving and returning, then displays completion', async () => {
    await show(response());
    expect(text()).toContain('processing');
    await show(null);
    expect(timers.size).toBe(0);
    await show(response());
    expect(text()).toContain('processing');
    getSummary = async () => response({ status: 'completed', data: { markdown: 'Finished summary' }, meetingName: 'New title' });
    await tick();
    expect(text()).toContain('completed');
    expect(text()).toContain('Finished summary');
    expect(text()).toContain('New title');
    expect(timers.size).toBe(0);
  });

  test('keeps regeneration loading with old content and restores content on failure', async () => {
    await show(response({ data: { markdown: 'Previous summary' } }));
    expect(text()).toContain('processing');
    getSummary = async () => response({ status: 'failed', error: 'Model unavailable', data: { markdown: 'Previous summary' } });
    await tick();
    expect(text()).toContain('completed');
    expect(text()).toContain('Previous summary');
  });

  test('shows a failure that happened while the meeting was closed', async () => {
    await show(response({ status: 'failed', error: 'Model unavailable' }));
    expect(text()).toContain('error');
    expect(text()).toContain('Model unavailable');
    expect(timers.size).toBe(0);
  });

  test('keeps restored notes and exposes a regeneration failure that happened while away', async () => {
    await show(response({ status: 'failed', error: 'Model unavailable', data: { markdown: 'Previous summary' } }));
    expect(state.summaryStatus).toBe('error');
    expect(text()).toContain('Model unavailable');
    expect(text()).toContain('Previous summary');
    expect(notify).not.toHaveBeenCalled();
  });

  test('ordinary rerenders keep the existing poll attached', async () => {
    const initial = response();
    await show(initial);
    const timer = [...timers.keys()][0];
    await show(initial);
    expect([...timers.keys()]).toEqual([timer]);
    getSummary = async () => response({ status: 'completed', data: { markdown: 'Finished summary' } });
    await tick();
    expect(state.summaryStatus).toBe('completed');
  });

  test('hydrates completed and cancelled records without replaying notifications', async () => {
    await show(response({ status: 'completed', data: { markdown: 'Finished while away' } }));
    expect(state.summaryStatus).toBe('completed');
    expect(text()).toContain('Finished while away');
    await show(null);
    await show(response({ status: 'cancelled', data: { markdown: 'Restored summary' } }));
    expect(state.summaryStatus).toBe('completed');
    expect(text()).toContain('Restored summary');
    expect(timers.size).toBe(0);
    expect(notify).not.toHaveBeenCalled();
  });

  test('ignores a response belonging to another meeting', async () => {
    await show(response({ meeting_id: 'meeting-b' }));
    expect(state.summaryStatus).toBe('idle');
    expect(timers.size).toBe(0);
  });

  test('Stop uses the restored process token', async () => {
    await show(response());
    await act(async () => state.handleStopGeneration());
    expect(invoke.mock.calls).toContainEqual(['api_cancel_summary', { meetingId: 'meeting-a', processId: 'attempt-a' }]);
    expect(state.summaryStatus).toBe('idle');
    expect(timers.size).toBe(0);
  });

  test('a late completion from meeting A cannot change meeting B', async () => {
    let resolve!: (value: SummaryProcessResponse) => void;
    getSummary = () => new Promise(done => { resolve = done; });
    await show(response());
    await tick();
    await show(response({ meeting_id: 'meeting-b', status: 'idle', start: null }), 'meeting-b');
    await act(async () => resolve(response({ status: 'completed', data: { markdown: 'Wrong meeting' } })));
    expect(state.summaryStatus).toBe('idle');
    expect(text()).not.toContain('Wrong meeting');
    expect(notify).not.toHaveBeenCalled();
  });

  test('leaving before the start response arrives keeps the backend job running for a later visit', async () => {
    let resolve!: (value: { process_id: string }) => void;
    startProcess = () => new Promise(done => { resolve = done; });
    await show(response({ status: 'idle', start: null }));
    let generation!: Promise<void>;
    await act(async () => { generation = state.handleGenerateSummary(); });
    await show(null);
    await act(async () => { resolve({ process_id: 'attempt-a' }); await generation; });
    expect(invoke.mock.calls.filter(([command]) => command === 'api_cancel_summary')).toEqual([]);
    expect(timers.size).toBe(0);
    await show(response());
    expect(state.summaryStatus).toBe('processing');
    getSummary = async () => response({ status: 'completed', data: { markdown: 'Finished summary' } });
    await tick();
    expect(state.summaryStatus).toBe('completed');
  });

  test('old in-flight poll cannot stop a resumed poll for the same process', async () => {
    let resolve!: (value: SummaryProcessResponse) => void;
    getSummary = () => new Promise(done => { resolve = done; });
    await show(response());
    await tick();
    await show(null);
    await show(response());
    await act(async () => resolve(response({ status: 'completed', data: { markdown: 'Finished summary' } })));
    getSummary = async () => response({ status: 'completed', data: { markdown: 'Finished summary' } });
    await tick();
    expect(state.summaryStatus).toBe('completed');
    expect(text()).toContain('Finished summary');
  });
});
