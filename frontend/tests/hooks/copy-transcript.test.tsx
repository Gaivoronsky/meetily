import { afterAll, beforeEach, expect, mock, test } from 'bun:test';
import { act, create } from 'react-test-renderer';

// Bun shares module mocks between test files; restore application modules after this suite.
const originalCore = { ...await import('@tauri-apps/api/core') };
const originalAnalytics = { ...await import('../../src/lib/analytics') };
const originalToast = { ...await import('sonner') };
const originalNavigator = Object.getOwnPropertyDescriptor(globalThis, 'navigator');
afterAll(() => {
  mock.module('@tauri-apps/api/core', () => originalCore);
  mock.module('../../src/lib/analytics', () => originalAnalytics);
  mock.module('sonner', () => originalToast);
  if (originalNavigator) Object.defineProperty(globalThis, 'navigator', originalNavigator);
  else Reflect.deleteProperty(globalThis, 'navigator');
});

let transcripts: Array<Record<string, unknown>>;
const invoke = mock(async (command: string, _args?: Record<string, string>): Promise<unknown> => {
  if (command === 'api_get_meeting_transcripts') return { transcripts, total_count: transcripts.length };
  if (command === 'get_meeting_speakers') return [{ key: 'spk_0', name: 'Anna', seconds: 5 }];
  if (['open_meeting_in', 'share_meeting', 'drag_meeting'].includes(command)) return null;
  if (command === 'api_detect_transcript_summary_language') return { language: 'en', reason: 'detected' };
  if (command === 'discuss_in_claude') return 'filled';
  throw new Error(`Unexpected command: ${command}`);
});
mock.module('@tauri-apps/api/core', () => ({ ...originalCore, invoke }));
mock.module('../../src/lib/analytics', () => ({ default: { trackCopy: async () => {} } }));
mock.module('sonner', () => ({ toast: { error() {}, success() {} } }));
const { useCopyOperations } = await import('../../src/hooks/meeting-details/useCopyOperations');

const writeText = mock(async (_text: string) => {});
beforeEach(() => {
  invoke.mockClear();
  writeText.mockClear();
  Object.defineProperty(globalThis, 'navigator', { configurable: true, value: { clipboard: { writeText } } });
});

async function open(edited: string | null = null): Promise<ReturnType<typeof useCopyOperations>> {
  let copy!: ReturnType<typeof useCopyOperations>;
  const Probe = () => {
    copy = useCopyOperations({
      meeting: { id: 'm', created_at: '2026-12-28T00:00:00Z' }, transcripts: [],
      meetingTitle: 'Planning', aiSummary: null, blockNoteSummaryRef: { current: edited === null ? null : { getMarkdown: async () => edited } as any },
    });
    return null;
  };
  await act(async () => { create(<Probe />); });
  return copy;
}

async function copiedLines(): Promise<string[]> {
  const copy = await open();
  await act(async () => { await copy.handleCopyTranscript(); });
  return writeText.mock.calls[0][0].split('\n').filter((line) => line.startsWith('[')).map((line) => line.trim());
}

test('copied text says who is speaking', async () => {
  transcripts = [
    { text: 'Shall we begin?', timestamp: '', audio_start_time: 1, speaker: 'spk_0' },
    { text: 'Yes.', timestamp: '', audio_start_time: 62, speaker: 'spk_1' },
  ];
  expect(await copiedLines()).toEqual(['[00:01] Anna: Shall we begin?', '[01:02] Speaker 2: Yes.']);
});

test('a program and the mouse get the same file as the sharing menu', async () => {
  transcripts = [{ text: 'Shall we begin?', timestamp: '', audio_start_time: 1, speaker: 'spk_0' }];
  const { handleExport } = await open();
  await act(async () => { await handleExport('share_meeting'); });
  await act(async () => { await handleExport('open_meeting_in', 'com.example.editor'); });
  await act(async () => { await handleExport('drag_meeting'); });
  const [shared, opened, dragged] = ['share_meeting', 'open_meeting_in', 'drag_meeting'].map((wanted) => invoke.mock.calls.find(([command]) => command === wanted)![1]);
  expect(shared!.text).toContain('Anna: Shall we begin?');
  expect(opened).toEqual({ ...shared, program: 'com.example.editor' });
  expect(dragged).toEqual(shared);
});

test('Claude gets the summary as it is on the page, also with changes that are not saved', async () => {
  transcripts = [{ text: 'Shall we begin?', timestamp: '', audio_start_time: 1, speaker: 'spk_0' }];
  const { handleDiscuss } = await open('Changed by hand');
  await act(async () => { await handleDiscuss(); });
  const [, given] = invoke.mock.calls.find(([command]) => command === 'discuss_in_claude')!;
  expect(given!.whole).toContain('“Planning”');
  expect(given!.meeting).toContain('## Summary\n\nChanged by hand\n\n## Transcript');
});

test('text without speakers is copied as before', async () => {
  transcripts = [{ text: 'Shall we begin?', timestamp: '', audio_start_time: 1 }];
  expect(await copiedLines()).toEqual(['[00:01] Shall we begin?']);
  expect(invoke.mock.calls.some(([command]) => command === 'get_meeting_speakers')).toBe(false);
});
