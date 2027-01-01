import { afterAll, beforeEach, describe, expect, mock, test } from 'bun:test';
import { act, create } from 'react-test-renderer';

// Bun shares module mocks between test files; restore application modules after this suite.
const originalCore = { ...await import('@tauri-apps/api/core') };
const originalToast = { ...await import('sonner') };
const originalNavigator = Object.getOwnPropertyDescriptor(globalThis, 'navigator');
afterAll(() => {
  mock.module('@tauri-apps/api/core', () => originalCore);
  mock.module('sonner', () => originalToast);
  if (originalNavigator) Object.defineProperty(globalThis, 'navigator', originalNavigator);
  else Reflect.deleteProperty(globalThis, 'navigator');
});

let transcripts: Array<Record<string, unknown>>;
let speakers: Array<Record<string, unknown>>;
let tasks: Array<Record<string, unknown>>;
/** What Rust can say about voices, by its command */
let voices: Record<string, unknown>;
const invoke = mock(async (command: string, _args?: Record<string, string>): Promise<unknown> => {
  if (command === 'api_get_meeting_transcripts') return { transcripts, total_count: transcripts.length };
  if (command === 'get_meeting_speakers') return speakers;
  if (command === 'get_meeting_tasks') return { tasks, search: { state: 'done' } };
  if (command in voices) return voices[command];
  if (['open_meeting_in', 'share_meeting', 'drag_meeting', 'save_meeting_file'].includes(command)) return null;
  if (command === 'api_get_summary') return { status: 'completed', data: { markdown: 'All is well.' } };
  if (command === 'api_detect_transcript_summary_language') return { language: 'en', reason: 'detected' };
  if (command === 'discuss_in_claude') return 'filled';
  throw new Error(`Unexpected command: ${command}`);
});
mock.module('@tauri-apps/api/core', () => ({ ...originalCore, invoke }));
mock.module('sonner', () => ({ toast: { error() {}, success() {} } }));
const { useCopyOperations } = await import('../../src/hooks/meeting-details/useCopyOperations');
const { savedMeetingFile } = await import('../../src/lib/meetingFile');

const writeText = mock(async (_text: string) => {});
beforeEach(() => {
  speakers = [{ key: 'spk_0', name: 'Anna', seconds: 5 }];
  voices = {};
  tasks = [];
  invoke.mockClear();
  writeText.mockClear();
  Object.defineProperty(globalThis, 'navigator', { configurable: true, value: { clipboard: { writeText } } });
});

async function open(edited: string | null = null): Promise<ReturnType<typeof useCopyOperations>> {
  let copy!: ReturnType<typeof useCopyOperations>;
  const Probe = () => {
    copy = useCopyOperations({
      meeting: { id: 'm', created_at: '2026-12-28T00:00:00Z' }, transcripts: [],
      meetingTitle: 'Planning', aiSummary: edited === null ? null : { markdown: edited }, blockNoteSummaryRef: { current: edited === null ? null : { getMarkdown: async () => edited } as any },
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

test('copied notes have no times', async () => {
  const { handleCopyNotes } = await open();
  await act(async () => { await handleCopyNotes('- Ask Anna [04:06]\n  - and Boris [75:12]\nAt 14:30'); });
  expect(writeText.mock.calls).toEqual([['- Ask Anna\n  - and Boris\nAt 14:30']]);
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

test('no text that leaves the page tells anything about voices', async () => {
  transcripts = ['Shall we begin?', 'It is ready.', 'Not yet.', 'One is missing.'].map((text, i) => ({ text, timestamp: '', audio_start_time: i, speaker: `spk_${i}` }));
  // The user has named Anna, and Tandem has named Boris. It asks about the third one, and the user has refused somebody for the fourth one
  const names = [['Anna', 'anna'], ['Boris', 'boris'], [null, null], [null, null]];
  speakers = names.map(([name, person_id], i) => ({ key: `spk_${i}`, name, person_id, seconds: 20 }));
  const about = (speaker_key: string, state: string, name: string) => ({ speaker_key, state, name, person_id: name.toLowerCase() });
  const sample = { id: 'voice-5ec2e75ec2e7', person_id: 'anna', meeting_id: 'm', title: 'Planning', date: null, seconds: 20 };
  voices = {
    get_voice_answers: [about('spk_1', 'named', 'Boris'), about('spk_2', 'ask', 'Martha'), about('spk_3', 'refused', 'Rufus')],
    get_voices: [sample], get_person_voices: [sample], get_voice_sound: [82, 73, 70, 70],
  };
  const { handleCopyTranscript, handleExport, handleDiscuss } = await open('All is well.');
  const given = (command: string) => invoke.mock.calls.find(([called]) => called === command)![1]!;
  await act(async () => { await handleCopyTranscript(); });
  const texts: Record<string, string> = { copied: writeText.mock.calls[0][0] };
  for (const command of ['save_meeting_file', 'share_meeting', 'open_meeting_in', 'drag_meeting'] as const) {
    await act(async () => { await handleExport(command, 'com.example.editor'); });
    texts[command] = given(command).text;
  }
  await act(async () => { await handleDiscuss(); });
  texts.discussed = given('discuss_in_claude').whole;
  texts.pasted = given('discuss_in_claude').meeting;
  texts['dragged from a list'] = (await savedMeetingFile({ id: 'm', title: 'Planning', started: null })).text;
  for (const [way, text] of Object.entries(texts)) {
    const lines = text.split('\n').filter((line) => line.startsWith('[')).map((line) => line.trim());
    expect([way, lines]).toEqual([way, ['[00:00] Anna: Shall we begin?', '[00:01] Boris: It is ready.', '[00:02] Speaker 3: Not yet.', '[00:03] Speaker 4: One is missing.']]);
    expect([way, text.match(/martha|rufus|voice|refused|recognized by/i)]).toEqual([way, null]);
  }
});

test('text without speakers is copied as before', async () => {
  transcripts = [{ text: 'Shall we begin?', timestamp: '', audio_start_time: 1 }];
  expect(await copiedLines()).toEqual(['[00:01] Shall we begin?']);
  expect(invoke.mock.calls.some(([command]) => command === 'get_meeting_speakers')).toBe(false);
});

describe('the open tasks', () => {
  const SUMMARY = 'The launch stays.\n\n- The price stays [04:06]';
  const [anna, you] = [{ name: 'Anna', is_user: false, person_id: 'anna' }, { name: 'You', is_user: true, person_id: null }];
  const task = (text: string, more: object) => ({ id: text, text, owner: you, due_on: null, due_words: null, state: 'open', quote: 'I will do it', ...more });
  beforeEach(() => {
    transcripts = [{ text: 'Shall we begin?', timestamp: '', audio_start_time: 246 }];
    tasks = [task('Send the contract', { owner: anna, due_on: '2027-01-08' }), task('Call the bank', {}), task('Pay', { state: 'done' }), task('Ask for more money', { quote: null })];
  });
  const LIST = '- [ ] Call the bank\n- [ ] Anna: Send the contract (2027-01-08)';

  test('are in a copy of the summary, which has no times', async () => {
    const { handleCopySummary } = await open(SUMMARY);
    await act(async () => { await handleCopySummary(); });
    expect(writeText.mock.calls[0][0]).toEndWith(`---\n\nThe launch stays.\n\n${LIST}\n\n- The price stays`);
  });

  test('are in every file, where the times have their lines', async () => {
    const { handleExport } = await open(SUMMARY);
    await act(async () => { await handleExport('share_meeting'); });
    const [, shared] = invoke.mock.calls.find(([command]) => command === 'share_meeting')!;
    expect(shared!.text).toContain(`## Summary\n\nThe launch stays.\n\n${LIST}\n\n- The price stays [04:06]\n\n## Transcript\n\n[04:06] Shall we begin?`);
    expect((await savedMeetingFile({ id: 'm', title: 'Planning', started: null })).text).toContain(`## Summary\n\nAll is well.\n\n${LIST}\n\n## Transcript`);
  });

  test('are in no text at all if they come only from the notes, and in no letter', async () => {
    const LETTER = '**Subject:** The launch\n\nHi everybody,\n\nit stays.';
    for (const [summary, count] of [[SUMMARY, 2], [LETTER, 0]] as const) {
      const { handleCopySummary, handleExport, handleDiscuss } = await open(summary);
      invoke.mockClear();
      writeText.mockClear();
      await act(async () => { await handleCopySummary(); });
      await act(async () => { await handleExport('save_meeting_file'); });
      await act(async () => { await handleDiscuss(); });
      const given = (command: string) => invoke.mock.calls.find(([called]) => called === command)![1]!;
      for (const text of [writeText.mock.calls[0][0], given('save_meeting_file').text, given('discuss_in_claude').whole]) {
        expect([text.match(/^- \[ \] /gm)?.length ?? 0, text.includes('more money')]).toEqual([count, false]);
      }
      expect(given('discuss_in_claude').request.includes('An open task')).toBe(count > 0);
    }
  });

  test('are not in the file of a meeting without a summary', async () => {
    const { handleExport } = await open();
    await act(async () => { await handleExport('share_meeting'); });
    expect(invoke.mock.calls.find(([command]) => command === 'share_meeting')![1]!.text).toBe('# Planning\n\n' + new Date('2026-12-28T00:00:00Z').toLocaleString(undefined, { dateStyle: 'long', timeStyle: 'short' }) + '\n\n## Transcript\n\n[04:06] Shall we begin?\n');
    expect(invoke.mock.calls.some(([command]) => command === 'get_meeting_tasks')).toBe(false);
  });
});
