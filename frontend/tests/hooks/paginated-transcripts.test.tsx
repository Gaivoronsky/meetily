import { afterAll, afterEach, beforeEach, describe, expect, mock, setSystemTime, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
import type { MeetingMetadata, PaginatedTranscriptsResponse } from '../../src/types';

const originalCore = { ...await import('@tauri-apps/api/core') };
type Request = {
  command: string;
  args: Record<string, unknown>;
  resolve: (value: unknown) => void;
  reject: (reason: unknown) => void;
};
const requests: Request[] = [];
const invoke = mock((command: string, args: Record<string, unknown>) => new Promise((resolve, reject) => {
  requests.push({ command, args, resolve, reject });
}));
mock.module('@tauri-apps/api/core', () => ({ ...originalCore, invoke }));
const { usePaginatedTranscripts } = await import('../../src/hooks/usePaginatedTranscripts');
// With braces: if it is what the hook returns, bun ignores what later files put in the place of this module
afterAll(() => { mock.module('@tauri-apps/api/core', () => originalCore); });

let state: ReturnType<typeof usePaginatedTranscripts>;
let renderer: ReactTestRenderer | undefined;
function View({ meetingId, lineId, lineTimes }: { meetingId: string | null; lineId?: string | null; lineTimes?: number }) {
  state = usePaginatedTranscripts({ meetingId, lineId, lineTimes });
  return <output>{state.metadata?.id}:{state.transcripts.map(t => t.text).join(',')}</output>;
}
beforeEach(() => {
  requests.length = 0;
  invoke.mockClear();
  mock.module('@tauri-apps/api/core', () => ({ ...originalCore, invoke }));
});
afterEach(async () => {
  if (renderer) await act(async () => renderer!.unmount());
  renderer = undefined;
});
async function show(meetingId: string | null, lineId?: string | null, lineTimes?: number) {
  await act(async () => {
    const view = <View meetingId={meetingId} lineId={lineId} lineTimes={lineTimes} />;
    if (renderer) renderer.update(view);
    else renderer = create(view);
  });
}
function request(command: 'metadata' | 'transcripts', meetingId: string, index = 0) {
  const result = requests.filter(r => r.command === `api_get_meeting_${command}` && r.args.meetingId === meetingId)[index];
  expect(result).toBeDefined();
  return result;
}
const metadata = (id: string): MeetingMetadata => ({ id, title: id, created_at: '2026-09-07', updated_at: '2026-09-07' });
const page = (text: string, hasMore = false): PaginatedTranscriptsResponse => ({
  transcripts: [{ id: text, text, timestamp: '00:00', audio_start_time: 0 }],
  total_count: hasMore ? 2 : 1, has_more: hasMore,
});
async function resolve(req: Request, value: unknown) {
  await act(async () => { req.resolve(value); });
}
async function load(meetingId: string, hasMore = false) {
  await show(meetingId);
  await resolve(request('metadata', meetingId), metadata(meetingId));
  await resolve(request('transcripts', meetingId), page(meetingId, hasMore));
}

describe('paginated transcript request ownership', () => {
  test('ignores late A metadata after B finishes and does not start A transcripts', async () => {
    await show('A');
    const stale = request('metadata', 'A');
    await load('B');
    await resolve(stale, metadata('A'));
    expect(state.metadata?.id).toBe('B');
    expect(state.transcripts[0].text).toBe('B');
    expect(state.isLoading).toBe(false);
    expect(requests.filter(r => r.command === 'api_get_meeting_transcripts' && r.args.meetingId === 'A')).toHaveLength(0);
  });

  test('late A transcripts cannot replace B or finish its loading state', async () => {
    await show('A');
    await resolve(request('metadata', 'A'), metadata('A'));
    const stale = request('transcripts', 'A');
    await show('B');
    await resolve(stale, page('A'));
    expect(state.isLoading).toBe(true);
    expect(state.transcripts).toEqual([]);
    await resolve(request('metadata', 'B'), metadata('B'));
    await resolve(request('transcripts', 'B'), page('B'));
    expect(state.metadata?.id).toBe('B');
    expect(state.transcripts[0].text).toBe('B');
  });

  test('returning A to B to A does not revive the first A request', async () => {
    await show('A');
    const stale = request('metadata', 'A');
    await show('B');
    await show('A');
    await resolve(request('metadata', 'A', 1), { ...metadata('A'), title: 'Current A' });
    await resolve(request('transcripts', 'A'), page('Current A'));
    await resolve(stale, { ...metadata('A'), title: 'Old A' });
    expect(state.metadata?.title).toBe('Current A');
    expect(state.transcripts[0].text).toBe('Current A');
    expect(state.isLoading).toBe(false);
    expect(requests.filter(r => r.command === 'api_get_meeting_transcripts' && r.args.meetingId === 'A')).toHaveLength(1);
  });

  test('a stale failure cannot add an error or clear current loading', async () => {
    await show('A');
    const stale = request('metadata', 'A');
    await show('B');
    await act(async () => { stale.reject(new Error('A unavailable')); });
    expect(state.error).toBeNull();
    expect(state.isLoading).toBe(true);
  });

  test('newest refetch wins over an earlier request for the same meeting', async () => {
    await load('A');
    await act(async () => { void state.refetch(); });
    await resolve(request('metadata', 'A', 1), metadata('A'));
    const stale = request('transcripts', 'A', 1);
    await act(async () => { void state.refetch(); });
    await resolve(request('metadata', 'A', 2), metadata('A'));
    await resolve(request('transcripts', 'A', 2), page('newest'));
    await resolve(stale, page('stale'));
    expect(state.transcripts[0].text).toBe('newest');
    expect(state.isLoading).toBe(false);
  });

  test('old loadMore cannot append data or clear the next meeting loadMore lock', async () => {
    await load('A', true);
    await act(async () => { void state.loadMore(); });
    const stale = request('transcripts', 'A', 1);
    await load('B', true);
    await act(async () => { void state.loadMore(); });
    const current = request('transcripts', 'B', 1);
    await resolve(stale, page('old extra'));
    expect(state.isLoadingMore).toBe(true);
    expect(state.transcripts.map(t => t.text)).toEqual(['B']);
    await resolve(current, page('B extra'));
    expect(state.isLoadingMore).toBe(false);
    expect(state.transcripts.map(t => t.text)).toEqual(['B', 'B extra']);
  });

  test('a failed loadMore keeps the meeting and can be repeated', async () => {
    await load('A', true);
    await act(async () => { void state.loadMore(); });
    await act(async () => { request('transcripts', 'A', 1).reject(new Error('Database is locked')); });
    expect(state.error).toBeNull();
    expect(state.loadMoreFailed).toBe(true);
    expect(state.transcripts.map(t => t.text)).toEqual(['A']);

    await act(async () => { await new Promise(done => setTimeout(done, 110)); });
    await act(async () => { void state.loadMore(); });
    expect(state.loadMoreFailed).toBe(false);
    await resolve(request('transcripts', 'A', 2), page('A extra'));
    expect(state.transcripts.map(t => t.text)).toEqual(['A', 'A extra']);
  });

  test('reset invalidates pending reads and null to same meeting reloads', async () => {
    await show('A');
    const stale = request('metadata', 'A');
    await act(async () => { state.reset(); });
    await resolve(stale, metadata('A'));
    expect(state.metadata).toBeNull();
    await show(null);
    await show('A');
    await resolve(request('metadata', 'A', 1), metadata('A'));
    await resolve(request('transcripts', 'A'), page('fresh'));
    expect(state.transcripts[0].text).toBe('fresh');
  });

  test('unmount prevents a pending metadata read from starting transcript IPC', async () => {
    await show('A');
    const stale = request('metadata', 'A');
    await act(async () => { renderer!.unmount(); });
    renderer = undefined;
    await resolve(stale, metadata('A'));
    expect(requests).toHaveLength(1);
  });
});

describe('a line that the address leads to', () => {
  const offsets = (meetingId = 'A') => requests.filter(r => r.command === 'api_get_meeting_transcripts' && r.args.meetingId === meetingId).map(r => r.args.offset);
  /** The lines from this one on, of a meeting with so many */
  const lines = (offset: number, total: number): PaginatedTranscriptsResponse => {
    const count = Math.min(100, total - offset);
    return {
      transcripts: Array.from({ length: count }, (_, index) => ({ id: `line-${offset + index}`, text: 'Hello', timestamp: '', audio_start_time: offset + index })),
      total_count: total, has_more: offset + count < total,
    };
  };
  /** Answers every request for lines until there is no new one */
  async function answer(total: number, meetingId = 'A') {
    for (let next = 0; next < requests.length; next++) {
      const { command, args } = requests[next];
      if (command === 'api_get_meeting_transcripts' && args.meetingId === meetingId) await resolve(requests[next], lines(args.offset as number, total));
    }
  }
  async function open(lineId: string, total: number) {
    await show('A', lineId);
    await resolve(request('metadata', 'A'), metadata('A'));
    await answer(total);
  }
  // The clock stands still: the pages come faster than somebody can scroll
  beforeEach(() => { setSystemTime(new Date('2026-12-30T12:00:00Z')); });
  afterEach(() => { setSystemTime(); });

  test('is looked for page after page, and no page after it is loaded', async () => {
    await open('line-250', 500);
    expect(offsets()).toEqual([0, 100, 200]);
    expect(state.transcripts.some(({ id }) => id === 'line-250')).toBe(true);
    expect([state.hasMore, state.isLoadingMore]).toEqual([true, false]);
  });

  test('needs nothing more in the first page', async () => {
    await open('line-99', 500);
    expect(offsets()).toEqual([0]);
  });

  test('ends the search at the last page if there is no such line any more', async () => {
    await open('gone', 250);
    expect(offsets()).toEqual([0, 100, 200]);
    expect([state.loadedCount, state.hasMore, state.error, state.loadMoreFailed]).toEqual([250, false, null, false]);
  });

  test('is not looked for any more after a page that could not be read', async () => {
    await show('A', 'line-450');
    await resolve(request('metadata', 'A'), metadata('A'));
    await resolve(request('transcripts', 'A'), lines(0, 500));
    await act(async () => { request('transcripts', 'A', 1).reject(new Error('Database is locked')); });
    expect(offsets()).toEqual([0, 100]);
    expect([state.error, state.loadMoreFailed, state.loadedCount]).toEqual([null, true, 100]);
    // The user asks for this page, not for all of them
    setSystemTime(new Date('2026-12-30T12:01:00Z'));
    await act(async () => { void state.loadMore(); });
    await resolve(request('transcripts', 'A', 2), lines(100, 500));
    expect(offsets()).toEqual([0, 100, 100]);
    expect(state.loadedCount).toBe(200);
  });

  test('is looked for once the meeting could be read', async () => {
    await show('A', 'line-150');
    await resolve(request('metadata', 'A'), metadata('A'));
    await act(async () => { request('transcripts', 'A').reject(new Error('Database is locked')); });
    expect(state.error).not.toBeNull();
    await act(async () => { void state.refetch(); });
    await resolve(request('metadata', 'A', 1), metadata('A'));
    await answer(500);
    expect(offsets()).toEqual([0, 0, 100]);
  });

  test('can be another one while the meeting is open', async () => {
    await open('line-150', 500);
    await show('A', 'line-20');
    expect(offsets()).toEqual([0, 100]);
    await show('A', 'line-320');
    await answer(500);
    expect(offsets()).toEqual([0, 100, 200, 300]);
    expect(requests.filter(({ command }) => command === 'api_get_meeting_metadata')).toHaveLength(1);
  });

  test('is not looked for again when the meeting is read again', async () => {
    await open('line-150', 500);
    await act(async () => { void state.refetch(); });
    await resolve(request('metadata', 'A', 1), metadata('A'));
    await answer(500);
    expect(offsets()).toEqual([0, 100, 0]);
  });

  test('is looked for again after another click, also if the meeting was read again meanwhile', async () => {
    await open('line-150', 500);
    await show('A', 'line-150', 1);
    // It is there
    expect(offsets()).toEqual([0, 100]);
    await act(async () => { void state.refetch(); });
    await resolve(request('metadata', 'A', 1), metadata('A'));
    await answer(500);
    expect(offsets()).toEqual([0, 100, 0]);
    await show('A', 'line-150', 2);
    await answer(500);
    expect(offsets()).toEqual([0, 100, 0, 100]);
    expect(state.transcripts.some(({ id }) => id === 'line-150')).toBe(true);
  });

  test('of another meeting waits for the first page of that one', async () => {
    await load('B', true);
    await show('A', 'line-150');
    expect(offsets()).toEqual([]);
    await resolve(request('metadata', 'A'), metadata('A'));
    expect(offsets()).toEqual([0]);
    await answer(500);
    expect(offsets()).toEqual([0, 100]);
    expect(offsets('B')).toEqual([0]);
  });
});
