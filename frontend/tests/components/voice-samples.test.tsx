import React, { createContext, useContext, useSyncExternalStore } from 'react';
import { afterAll, afterEach, beforeEach, describe, expect, jest, mock, test } from 'bun:test';
import { act, create, type ReactTestInstance, type ReactTestRenderer } from 'react-test-renderer';
import type { Person, PersonMeeting } from '../../src/lib/people';

// The page of a person and the list of people are real, with the player and with what knows of a recording and a dictation

const paths = ['@tauri-apps/api/core', '@tauri-apps/api/event', 'next/navigation', 'next/link', 'sonner', '../../src/components/ui/dialog', '../../src/components/ui/dropdown-menu'];
const originals = await Promise.all(paths.map(async (path) => ({ ...await import(path) })));
afterAll(() => { paths.forEach((path, index) => mock.module(path, () => originals[index])); });
const replace = (index: number, parts: object) => mock.module(paths[index], () => ({ ...originals[index], ...parts }));

interface Sample { id: string; person_id: string; meeting_id: string | null; title: string; date: string | null; seconds: number }
/** What Rust has. Of the samples of one person the best one is first */
let rust: { people: Person[]; samples: Sample[]; meetings: Array<{ id: string; title: string; started: string | null }>; said: PersonMeeting[] };
/** What a command does instead. An error is thrown as it is */
let does: Record<string, (args: any) => unknown>;
const usually: Record<string, (args: any) => unknown> = {
  get_people: () => rust.people,
  get_person_meetings: () => rust.said,
  get_voices: () => rust.samples.map(({ id, person_id, meeting_id, seconds }) => ({ id, person_id, meeting_id, seconds })),
  get_person_voices: ({ id }) => rust.samples.filter(({ person_id }) => person_id === id).map(({ person_id: _, ...sample }) => sample),
  get_meetings_for_voice: () => rust.meetings,
  get_voice_sound: () => new ArrayBuffer(44),
  // As in Rust, the event comes before the answer
  delete_voice: async ({ id }) => { rust.samples = rust.samples.filter((sample) => sample.id !== id); await tell('voices-changed'); },
  get_live_dictation: () => ({ listening: null, slow: null }),
  get_recording_state: () => ({ is_recording: false, is_paused: false, is_active: false, recording_duration: null, active_duration: null }),
};
const asked: Array<[string, any]> = [];
replace(0, {
  invoke: async (command: string, args?: any) => {
    asked.push([command, args]);
    const work = does[command] ?? usually[command];
    if (!work) throw new Error(`Nobody has said what ${command} does`);
    return work(args);
  },
});
const calls = (command: string) => asked.filter(([name]) => name === command).map(([, args]) => args);
const handlers = new Map<string, Set<(event: { payload: any }) => void>>();
const tell = async (name: string, payload: unknown = null) => { handlers.get(name)?.forEach((handler) => handler({ payload })); };
const emit = (name: string, payload?: unknown) => act(async () => { await tell(name, payload); });
replace(1, {
  listen: async (name: string, handler: (event: { payload: any }) => void) => {
    handlers.set(name, (handlers.get(name) ?? new Set()).add(handler));
    return () => { handlers.get(name)!.delete(handler); };
  },
});

let address = '/people';
const readers = new Set<() => void>();
const go = (next: string) => { address = next; readers.forEach((read) => read()); };
const router = { push: go, replace: go, back() {} };
const subscribe = (read: () => void) => { readers.add(read); return () => { readers.delete(read); }; };
replace(2, {
  usePathname: () => address.split('?')[0], useRouter: () => router,
  useSearchParams: () => new URLSearchParams(useSyncExternalStore(subscribe, () => address).split('?')[1]),
});
replace(3, { default: ({ children, prefetch: _prefetch, ...props }: any) => <a {...props}>{children}</a> });
/** With the description, if there is one */
const messages: string[][] = [];
const say = (kind: string) => (text: string, more?: { description?: string }) => { messages.push([kind, text, ...more?.description ? [more.description] : []]); };
replace(4, { toast: { success: say('success'), error: say('error'), info: say('info'), warning: say('warning'), dismiss() {} } });
const Box = ({ children }: { children: React.ReactNode }) => <div>{children}</div>;
const IsOpen = createContext(false);
/** Of the last question, for the moment in which it has faded out. Until then it gets what the page says */
let onCloseAutoFocus: ((event: Event) => void) | undefined;
const Content = (props: { onCloseAutoFocus?: (event: Event) => void; children: React.ReactNode }) => {
  onCloseAutoFocus = props.onCloseAutoFocus;
  return useContext(IsOpen) ? <div role="dialog">{props.children}</div> : null;
};
replace(5, {
  Dialog: ({ open, children }: { open: boolean; children: React.ReactNode }) => <IsOpen.Provider value={open}>{children}</IsOpen.Provider>,
  DialogContent: Content, DialogDescription: Box, DialogFooter: Box, DialogHeader: Box, DialogTitle: Box,
});
replace(6, { DropdownMenu: Box, DropdownMenuTrigger: Box, DropdownMenuContent: () => null });

const { default: PeoplePage } = await import('../../src/app/people/page');
const { RecordingStateProvider } = await import('../../src/contexts/RecordingStateContext');
const { onFirstVoice } = await import('../../src/lib/voices');
const { dayLabel, timeOfDay } = await import('../../src/lib/time');

/** An audio element, as far as the hook knows it */
class Sound {
  currentTime = 0;
  playbackRate = 1;
  defaultPlaybackRate = 1;
  isPlaying = false;
  error = null;
  onloadedmetadata = () => {};
  onerror = () => {};
  address: string | null = null;
  constructor(public props: any) {}
  set src(address: string) {
    this.address = address;
    void Promise.resolve().then(() => this.onloadedmetadata());
  }
  get paused() { return !this.isPlaying; }
  play = async () => { this.isPlaying = true; this.props.onPlay(); };
  // The event comes later, as in a browser
  pause = () => {
    if (!this.isPlaying) return;
    this.isPlaying = false;
    queueMicrotask(() => { if (view) this.props.onPause(); });
  };
  removeAttribute = (name: string) => { if (name === 'src') this.address = null; };
  load = () => {};
}
let sounds: Sound[];
const focused: string[] = [];
const body = {};
/** `activeElement` is what has the focus */
const page = Object.assign(new EventTarget(), { body, activeElement: body as unknown, visibilityState: 'visible', getElementById: (id: string) => ({ scrollIntoView: () => { scrolledTo.push(id); } }) });
const scrolledTo: string[] = [];
const globals: Record<string, unknown> = { requestAnimationFrame: () => 1, cancelAnimationFrame: () => {}, window: new EventTarget(), document: page };
const originalGlobals = Object.keys(globals).map((name) => [name, Object.getOwnPropertyDescriptor(globalThis, name)] as const);
const { createObjectURL, revokeObjectURL } = URL;

const NOW = new Date(2026, 11, 30, 12);
const day = (date: number) => new Date(2026, 10, date, 10).toISOString();
const inWords = (date: string) => `${dayLabel(new Date(date))}, ${timeOfDay(new Date(date))}`;
const person = (name: string, meetings: number): Person => ({ id: name.toLowerCase(), name, meetings, seconds: 60, last: null });
const [anna, boris, maria] = [person('Anna', 12), person('Boris', 1), person('Maria', 0)];
const sample = (id: string, person_id: string, more: Partial<Sample> = {}): Sample => ({ id, person_id, meeting_id: `m-${id}`, title: `Meeting ${id}`, date: day(3), seconds: 30, ...more });
const many = (count: number) => Array.from({ length: count }, (_, index) => sample(`s${index}`, 'anna'));
const NOT_RECORDED = 'Not while something is recorded';
const NOT_DICTATED = 'Not while a dictation listens';

let view: ReactTestRenderer | undefined;
const textOf = (node: ReactTestInstance | string): string => (typeof node === 'string' ? node : node.children.map(textOf).join(''));
const shown = () => textOf(view!.root);
const buttons = () => view!.root.findAllByType('button');
/** Without the date of `sample`, which most tests do not need */
const short = (label?: string) => label?.replace(`, ${inWords(day(3))}`, '');
const named = (name: string) => buttons().filter((one) => [textOf(one).trim(), one.props['aria-label'], short(one.props['aria-label'])].includes(name));
const button = (name: string) => {
  expect([name, named(name).length]).toEqual([name, 1]);
  return named(name)[0];
};
/** As a click does: a button that is disabled does nothing */
const press = (name: string) => act(async () => { const { disabled, onClick } = button(name).props; if (!disabled) onClick(); });
const dialog = () => view!.root.findAllByProps({ role: 'dialog' })[0];
const answerWith = (name: string) => act(async () => { dialog().findAllByType('button').find((one) => textOf(one) === name)!.props.onClick(); });
const links = () => view!.root.findAllByType('a').map(({ props }) => props.href);
/** The buttons that play something, by what they are called */
const players = () => buttons().map(({ props }) => short(props['aria-label'])!).filter((name) => /^(Play|Stop) the/.test(name));
const heard = () => sounds.filter(({ isPlaying }) => isPlaying).map(({ address: from }) => from);
const pass = (ms: number) => act(async () => { jest.advanceTimersByTime(ms); });
const open = async (at: string) => {
  address = at;
  const createNodeMock = ({ type, props }: React.ReactElement<any>) => {
    if (type === 'audio') { sounds.push(new Sound(props)); return sounds.at(-1); }
    if (type === 'button' && props['aria-expanded'] !== undefined) return { focus: () => { focused.push('Add a sample'); } };
    // The list of meetings for a sample, and what is around it
    if (type === 'div' && props.onFocus) return { contains: (element: unknown) => element === 'a row' };
    if (type !== 'ul' || props['aria-label'] !== 'Samples') return null;
    return { children: Array.from({ length: 20 }, (_, index) => ({ querySelector: () => ({ focus: () => { focused.push(`row ${index}`); } }) })) };
  };
  await act(async () => { view = create(<RecordingStateProvider><PeoplePage /></RecordingStateProvider>, { createNodeMock }); });
  await pass(0);
};
const close = async () => {
  const last = view;
  view = undefined;
  await act(async () => last?.unmount());
};
/** An answer of Rust that comes when the test wants it */
const later = <T,>() => {
  let [finish, fail] = [(_: T) => {}, (_: string) => {}];
  const answer = new Promise<T>((done, refuse) => { [finish, fail] = [done, refuse]; });
  return { answer, finish: (value: T) => act(async () => finish(value)), fail: (reason: string) => act(async () => fail(reason)) };
};

const { log, error: logError } = console;
/** What fails on purpose is told in the console too */
const quietly = async (work: () => Promise<void>) => {
  console.error = () => {};
  try { await work(); } finally { console.error = logError; }
};
beforeEach(() => {
  jest.useFakeTimers({ now: NOW });
  // The provider tells every step of a recording
  console.log = () => {};
  rust = { people: [anna, boris, maria], samples: [], meetings: [], said: [{ id: 'm1', title: 'Weekly', started: day(3), seconds: 60, remarks: [{ id: 'l1', text: 'The plan is ready', start: 5 }] }] };
  [does, sounds] = [{}, []];
  for (const list of [asked, messages, focused, scrolledTo]) list.length = 0;
  page.activeElement = body;
  handlers.clear();
  for (const [name, value] of Object.entries(globals)) Object.defineProperty(globalThis, name, { configurable: true, writable: true, value });
  let count = 0;
  URL.createObjectURL = () => `blob:${calls('get_voice_sound').at(-1).id}-${++count}`;
  URL.revokeObjectURL = () => {};
});
afterEach(async () => {
  await close();
  jest.useRealTimers();
  console.log = log;
  for (const [name, original] of originalGlobals) {
    if (original) Object.defineProperty(globalThis, name, original);
    else Reflect.deleteProperty(globalThis, name);
  }
  Object.assign(URL, { createObjectURL, revokeObjectURL });
});

describe('the voice on the page of a person', () => {
  const rows = () => view!.root.findAllByProps({ 'aria-label': 'Samples' })[0].findAllByType('li');

  test('is above what was said, with the meeting and the date of each sample', async () => {
    rust.samples = [
      sample('a', 'anna', { title: 'Kickoff' }), sample('b', 'anna', { title: 'Deleted one', meeting_id: null }), sample('c', 'anna', { title: ' ', date: null }), sample('d', 'boris'),
    ];
    await open('/people?id=anna');
    expect(rows().map(textOf)).toEqual([`Kickoff${inWords(day(3))}`, `Deleted one${inWords(day(3))}`, 'Untitled meetingUnknown date']);
    // The meeting of the second one is not there any more
    expect(links().filter((href) => href.startsWith('/meeting-details'))).toEqual(['/meeting-details?id=m-a&from=person', '/meeting-details?id=m-c&from=person', '/meeting-details?id=m1&line=l1']);
    expect(view!.root.findAllByType('h2').map(textOf)[0]).toBe('Voice');
    expect(shown().indexOf('Kickoff')).toBeLessThan(shown().indexOf('The plan is ready'));
    expect(players()).toEqual(['Play the sample from Kickoff', 'Play the sample from Deleted one', 'Play the sample from Untitled meeting']);
  });

  test('is there for somebody without a meeting, while the meetings load, during a search and after an error', async () => {
    rust.samples = [sample('a', 'maria', { title: 'Kickoff', meeting_id: null })];
    rust.said = [];
    await open('/people?id=maria');
    expect(shown()).toContain('Nothing said yet');
    expect(shown()).toContain('Kickoff');
    await close();

    rust.samples = [sample('a', 'anna', { title: 'Kickoff' })];
    const loading = later<PersonMeeting[]>();
    does.get_person_meetings = () => loading.answer;
    await open('/people?id=anna');
    expect(shown()).toContain('Loading meetings...');
    expect(shown()).toContain('Kickoff');
    await loading.finish([]);
    does.get_person_meetings = ({ query }) => { if (query === 'x') return []; throw 'The meetings of this person could not be loaded.'; };
    for (const [query, answer] of [['x', 'Nobody said that'], ['y', 'The meetings of this person could not be loaded.']]) {
      await act(async () => { view!.root.findByType('input').props.onChange({ target: { value: query } }); });
      await pass(200);
      expect(shown()).toContain(answer);
      expect(shown()).toContain('Kickoff');
    }
  });

  test('is not drawn again by typing, also with the open list of meetings', async () => {
    let drawn = 0;
    const counted = (title: string) => ({ get title() { drawn += 1; return title; } });
    does.get_person_voices = () => [Object.assign(counted('Kickoff'), { id: 'a', meeting_id: null, date: null, seconds: 30 })];
    does.get_meetings_for_voice = () => [Object.assign(counted('Review'), { id: 'r', started: null })];
    await open('/people?id=anna');
    await press('Add a sample');
    const before = drawn;
    expect(before).toBeGreaterThan(1);
    for (const value of ['p', 'pl']) await act(async () => { view!.root.findByType('input').props.onChange({ target: { value } }); });
    expect(drawn).toBe(before);
  });

  test('is not known yet without a sample', async () => {
    rust.samples = [sample('b', 'boris')];
    await open('/people?id=anna');
    expect(shown()).toContain('Tandem does not know this voice yet.');
    expect(players()).toEqual([]);
    button('Add a sample');
  });

  test('shows three samples, and all of them only if the user wants them', async () => {
    rust.samples = many(3);
    await open('/people?id=anna');
    expect([players().length, shown().includes('Show all')]).toEqual([3, false]);
    rust.samples = many(10);
    await emit('voices-changed');
    expect(players()).toHaveLength(3);
    await press('Show all 10');
    expect(players()).toHaveLength(10);
    expect(shown()).not.toContain('Show all');
    // The button that had the focus is gone
    expect(focused).toEqual(['row 3']);
  });

  test('that cannot be loaded says why, and can be loaded again', () => quietly(async () => {
    does.get_person_voices = () => { throw 'The samples of this voice could not be loaded.'; };
    await open('/people?id=anna');
    expect(shown()).toContain('The samples of this voice could not be loaded.');
    expect(shown()).not.toContain('does not know this voice');
    expect(shown()).toContain('The plan is ready');
    does = {};
    rust.samples = many(1);
    await press('Try again');
    expect(players()).toHaveLength(1);
    expect(shown()).not.toContain('could not be loaded');
  }));

  test('an old answer that comes late does not win over a newer one', async () => {
    const [first, second] = [later<Sample[]>(), later<Sample[]>()];
    const waiting = [first.answer, second.answer];
    does.get_person_voices = () => waiting.shift();
    await open('/people?id=anna');
    await emit('voices-changed');
    await second.finish([]);
    await first.finish(many(2));
    expect(shown()).toContain('Tandem does not know this voice yet.');
  });

  test('the place in the text is shown again only after the samples above it are there', async () => {
    await open('/people?id=anna');
    await act(async () => view!.root.findAllByType('a').find(({ props }) => props.href.endsWith('line=l1'))!.props.onClick());
    await close();
    const loading = later<Sample[]>();
    does.get_person_voices = () => loading.answer;
    await open('/people?id=anna');
    expect(shown()).toContain('The plan is ready');
    expect(scrolledTo).toEqual([]);
    await loading.finish(many(2));
    expect(scrolledTo).toEqual(['l1']);
  });
});

describe('a sample', () => {
  const play = (id: string) => press(`Play the sample from Meeting ${id}`);

  test('is loaded when it is played, and stops with a second click', async () => {
    rust.samples = many(2);
    await open('/people?id=anna');
    expect([sounds.length, calls('get_voice_sound')]).toEqual([0, []]);
    await play('s0');
    // All of it, so that the user hears whether somebody else is in it
    expect(calls('get_voice_sound')).toEqual([{ id: 's0', whole: true }]);
    expect(heard()).toEqual(['blob:s0-1']);
    expect(players()).toEqual(['Stop the sample from Meeting s0', 'Play the sample from Meeting s1']);
    await press('Stop the sample from Meeting s0');
    expect([heard(), players()[0]]).toEqual([[], 'Play the sample from Meeting s0']);
    // Only one is heard at a time
    await play('s0');
    await play('s1');
    expect(heard()).toEqual(['blob:s1-3']);
    expect(players()).toEqual(['Play the sample from Meeting s0', 'Stop the sample from Meeting s1']);
  });

  test('can be heard again after its end, from the beginning', async () => {
    rust.samples = many(1);
    await open('/people?id=anna');
    await play('s0');
    const [sound] = sounds;
    await act(async () => { Object.assign(sound, { isPlaying: false, currentTime: 8 }); sound.props.onPause(); sound.props.onEnded(); });
    expect(players()).toEqual(['Play the sample from Meeting s0']);
    await play('s0');
    expect(heard()).toHaveLength(1);
    expect(sounds.at(-1)!.currentTime).toBe(0);
  });

  test('without its clip says so, and is looked for again with the next click', () => quietly(async () => {
    rust.samples = many(1);
    does.get_voice_sound = () => { throw 'The sound of this sample is not there any more.'; };
    await open('/people?id=anna');
    await play('s0');
    expect(messages).toEqual([['error', 'The sound of this sample is not there any more']]);
    expect(players()).toEqual(['Play the sample from Meeting s0']);
    await play('s0');
    expect([calls('get_voice_sound').length, messages.length]).toEqual([2, 2]);
  }));

  const whyDisabled = () => buttons().filter(({ props }) => /^(Play|Stop) the/.test(props['aria-label'])).map(({ props }) => (props.disabled ? props.title : null));

  test.each([
    ['a recording', NOT_RECORDED, () => emit('recording-starting'), () => emit('recording-cancelled')],
    ['a recording that runs', NOT_RECORDED, () => emit('recording-started'), () => emit('recording-cancelled')],
    ['a dictation', NOT_DICTATED, () => emit('live-dictation', { listening: { mode_name: 'Note' }, slow: null }), () => emit('live-dictation', { listening: null, slow: null })],
    ['a dictation that does not begin after all', NOT_DICTATED, () => emit('dictation-starting'), () => emit('dictation-cancelled')],
    // The last one is saved until then, and says so while the microphone is still being opened
    ['the next dictation', NOT_DICTATED, async () => { await emit('dictation-starting'); await emit('live-dictation', { listening: null, slow: null }); }, async () => {
      await emit('live-dictation', { listening: { mode_name: 'Note' }, slow: null });
      await emit('live-dictation', { listening: null, slow: null });
    }],
  ])('is not played into %s, also if it is loaded already', async (_what, reason, begin, end) => {
    rust.samples = many(2);
    await open('/people?id=anna');
    await play('s0');
    const [sound] = sounds;
    expect(heard()).toHaveLength(1);
    await begin();
    expect(heard()).toEqual([]);
    expect(whyDisabled()).toEqual([reason, reason]);
    // Nothing is left that a key of the keyboard for music could play
    expect([sound.address, view!.root.findAllByType('audio').length]).toEqual([null, 0]);
    await play('s1');
    expect(calls('get_voice_sound')).toHaveLength(1);
    await end();
    expect(whyDisabled()).toEqual([null, null]);
    // Nor does it go on by itself
    expect([heard(), players()]).toEqual([[], ['Play the sample from Meeting s0', 'Play the sample from Meeting s1']]);
    await play('s0');
    expect(heard()).toHaveLength(1);
  });

  test('is not played while a recording is being ended', async () => {
    rust.samples = many(1);
    await open('/people?id=anna');
    await emit('recording-started');
    await emit('recording-stopped', {});
    expect(whyDisabled()).toEqual([NOT_RECORDED]);
  });

  test('that is still being loaded when a recording begins is not played, and nothing is said', async () => {
    rust.samples = many(1);
    const loading = later<ArrayBuffer>();
    does.get_voice_sound = () => loading.answer;
    await open('/people?id=anna');
    await play('s0');
    await emit('recording-starting');
    await loading.finish(new ArrayBuffer(44));
    expect([heard(), messages]).toEqual([[], []]);
  });

  test('cannot be played on a page that opens during a recording or a dictation', async () => {
    rust.samples = many(1);
    does.get_live_dictation = () => ({ listening: { mode_name: 'Note' }, slow: null });
    await open('/people?id=anna');
    expect(whyDisabled()).toEqual([NOT_DICTATED]);
    await close();
    does = { get_recording_state: () => ({ is_recording: true, is_paused: false, is_active: true }) };
    await open('/people?id=anna');
    expect(whyDisabled()).toEqual([NOT_RECORDED]);
  });

  test('is deleted after one question, and is not heard any more', async () => {
    rust.samples = many(2);
    await open('/people?id=anna');
    await play('s0');
    await press('Delete the sample from Meeting s0');
    expect(textOf(dialog())).toContain('Delete the sample from “Meeting s0”');
    await answerWith('Cancel');
    expect(dialog()).toBeUndefined();
    expect(calls('delete_voice')).toEqual([]);
    expect(heard()).toHaveLength(1);
    await press('Delete the sample from Meeting s0');
    await answerWith('Delete');
    expect(calls('delete_voice')).toEqual([{ id: 's0' }]);
    expect(dialog()).toBeUndefined();
    expect([heard(), players()]).toEqual([[], ['Play the sample from Meeting s1']]);
  });

  test('has its date in the names of its buttons and in the question', async () => {
    rust.samples = [sample('a', 'anna', { title: 'Weekly' }), sample('b', 'anna', { title: 'Weekly', date: day(10) }), sample('c', 'anna', { title: 'Weekly', date: null })];
    await open('/people?id=anna');
    const names = buttons().map(({ props }) => props['aria-label']).filter((name) => /the sample from/.test(name));
    const [first, second] = [inWords(day(3)), inWords(day(10))];
    expect(names).toEqual([
      `Play the sample from Weekly, ${first}`, `Delete the sample from Weekly, ${first}`, `Play the sample from Weekly, ${second}`, `Delete the sample from Weekly, ${second}`,
      'Play the sample from Weekly', 'Delete the sample from Weekly',
    ]);
    await press(`Delete the sample from Weekly, ${second}`);
    expect(textOf(dialog())).toContain(`Delete the sample from “Weekly” (${second})? This cannot be undone.`);
    await answerWith('Cancel');
    await act(async () => buttons().filter(({ props }) => props.title === 'Delete')[2].props.onClick());
    expect(textOf(dialog())).toContain('Delete the sample from “Weekly”? This cannot be undone.');
  });

  test('that is deleted gives the focus to Add a sample, because its button is gone', async () => {
    rust.samples = many(3);
    await open('/people?id=anna');
    /** The question has faded out. True if the page has moved the focus itself */
    const fadeOut = () => { let isMoved = false; onCloseAutoFocus!({ preventDefault: () => { isMoved = true; } } as Event); return isMoved; };
    await press('Delete the sample from Meeting s0');
    await answerWith('Cancel');
    // The button that has asked is there
    expect([fadeOut(), focused]).toEqual([false, []]);
    await press('Delete the sample from Meeting s0');
    await answerWith('Delete');
    expect([fadeOut(), focused]).toEqual([true, ['Add a sample']]);
    // Also if the samples of now come later than that
    does.get_person_voices = () => new Promise(() => {});
    await press('Delete the sample from Meeting s1');
    await answerWith('Delete');
    expect(players()).toHaveLength(2);
    expect([fadeOut(), focused]).toEqual([true, ['Add a sample', 'Add a sample']]);
  });

  test('keeps its question while nobody knows whether it is still there, and does not ask again by itself', () => quietly(async () => {
    rust.samples = many(2);
    await open('/people?id=anna');
    await press('Delete the sample from Meeting s0');
    does.get_person_voices = () => { throw 'The samples of this voice could not be loaded.'; };
    await emit('voices-changed');
    expect(dialog()).toBeDefined();
    await answerWith('Cancel');
    does = {};
    await press('Try again');
    expect(dialog()).toBeUndefined();
  }));

  test('that is the last one says what that means', async () => {
    rust.samples = many(1);
    await open('/people?id=anna');
    await press('Delete the sample from Meeting s0');
    expect(textOf(dialog())).toContain('Tandem will not recognize Anna any more.');
    does.delete_voice = () => { throw 'The sample could not be deleted.'; };
    await answerWith('Delete');
    expect(messages).toEqual([['error', 'The sample could not be deleted']]);
    // It can be tried again
    does = {};
    await answerWith('Delete');
    expect(dialog()).toBeUndefined();
    expect(shown()).toContain('Tandem does not know this voice yet.');
  });

  test('that was the last one when it was asked about still is while the samples cannot be loaded', () => quietly(async () => {
    for (const [count, isLast] of [[1, true], [2, false]] as const) {
      [rust.samples, does] = [many(count), {}];
      await open('/people?id=anna');
      await press('Delete the sample from Meeting s0');
      does.get_person_voices = () => { throw 'The samples of this voice could not be loaded.'; };
      await emit('voices-changed');
      expect(shown()).toContain('The samples of this voice could not be loaded.');
      expect(textOf(dialog()).includes('Tandem will not recognize Anna any more.')).toBe(isLast);
      await close();
    }
  }));

  test('that is gone meanwhile closes the question about it', async () => {
    rust.samples = many(2);
    await open('/people?id=anna');
    await press('Delete the sample from Meeting s0');
    rust.samples = [];
    await emit('voices-changed');
    expect(dialog()).toBeUndefined();
  });
});

describe('Add a sample', () => {
  const offered = () => view!.root.findAllByProps({ 'aria-label': 'Meetings for a sample' }).flatMap((list) => list.findAllByType('button'));
  const choose = (index: number) => act(async () => { offered()[index].props.onClick(); });
  /** What is around the list, and notices the focus */
  const area = () => view!.root.findAll(({ type, props }) => type === 'div' && props.onFocus)[0].props;
  const kickoff = { id: 'k', title: 'Kickoff', started: day(5) };
  const review = { id: 'r', title: 'Review', started: null };

  test('offers the meetings, and the row says that it works', async () => {
    rust.meetings = [kickoff, review];
    const work = later<boolean>();
    does.remember_voice = () => work.answer;
    await open('/people?id=anna');
    expect([offered(), calls('get_meetings_for_voice')]).toEqual([[], []]);
    await press('Add a sample');
    expect(calls('get_meetings_for_voice')).toEqual([{ id: 'anna' }]);
    expect(offered().map(textOf)).toEqual([`Kickoff${inWords(day(5))}`, 'ReviewUnknown date']);
    expect(shown()).not.toContain('The oldest sample goes');
    await choose(0);
    await choose(0);
    expect(calls('remember_voice')).toEqual([{ meetingId: 'k', personId: 'anna' }]);
    expect(offered().map(textOf)).toEqual(['Kickoff Making the sample...', 'ReviewUnknown date']);
    // Whoever closes the list still sees it there later
    await press('Add a sample');
    expect(offered()).toEqual([]);
    await press('Add a sample');
    expect(textOf(offered()[0])).toBe('Kickoff Making the sample...');
    rust.samples = [sample('new', 'anna', { title: 'Kickoff' })];
    rust.meetings = [review];
    await emit('voices-changed');
    await work.finish(false);
    expect(offered()).toEqual([]);
    expect(players()).toEqual(['Play the sample from Kickoff']);
    expect(messages).toEqual([['success', 'Tandem knows the voice of Anna now']]);
  });

  test('stays open with the reason if a meeting cannot give one', async () => {
    rust.meetings = [kickoff, review];
    const works = [later<boolean>(), later<boolean>()];
    does.remember_voice = ({ meetingId }) => works[meetingId === 'k' ? 0 : 1].answer;
    await open('/people?id=anna');
    await press('Add a sample');
    await choose(0);
    await works[0].fail('There seems to be more than one voice here, so Tandem has not remembered it.');
    expect(messages).toEqual([['error', 'Could not remember the voice of Anna', 'There seems to be more than one voice here, so Tandem has not remembered it.']]);
    expect(offered().map(textOf)).toEqual([`Kickoff${inWords(day(5))}`, 'ReviewUnknown date']);
    // It can be tried again, and another one beside it
    works[0] = later<boolean>();
    await choose(0);
    await choose(1);
    expect(calls('remember_voice')).toHaveLength(3);
    expect(offered().map(textOf)).toEqual(['Kickoff Making the sample...', 'Review Making the sample...']);
    // The list goes with the last one
    await works[1].finish(false);
    expect(offered()).toHaveLength(2);
    await works[0].finish(false);
    expect(offered()).toEqual([]);
  });

  test('says before the click where the voice stays, and that the person should be asked', async () => {
    await open('/people?id=anna');
    await press('Add a sample');
    expect(shown()).not.toContain('The voice stays on this computer.');
    rust.meetings = [kickoff];
    await emit('voices-changed');
    expect(shown()).toContain('The voice stays on this computer. Ask Anna first.');
  });

  test.each([
    ['is in the list', ['comes'], 'a row', ['Add a sample']],
    ['was in a row that is gone', ['comes'], 'nothing', ['Add a sample']],
    // The row still has it on this page then
    ['is in the list, and another app was in front', ['comes', 'other app'], 'a row', ['Add a sample']],
    ['was in a row that has gone while another app was in front', ['comes', 'other app'], 'nothing', ['Add a sample']],
    ['is somewhere else since the row is gone', ['comes'], 'the search', []],
    ['was taken out of the list', ['comes', 'goes'], 'nothing', []],
    ['was never there', [], 'nothing', []],
  ])('the focus goes back to the button when the list closes by itself: it %s', async (_what, before, now, expected) => {
    rust.meetings = [kickoff];
    const work = later<boolean>();
    does.remember_voice = () => work.answer;
    await open('/people?id=anna');
    await press('Add a sample');
    // A row that goes away tells nothing: React gives no blur for it
    for (const what of before) {
      page.activeElement = what === 'goes' ? body : 'a row';
      if (what === 'comes') area().onFocus();
      else area().onBlur({ target: 'a row' });
    }
    await choose(0);
    page.activeElement = now === 'nothing' ? body : now;
    await work.finish(false);
    expect([offered(), focused]).toEqual([[], expected]);
  });

  test('the focus in the last list says nothing about the next one', async () => {
    rust.meetings = [kickoff];
    does.remember_voice = () => false;
    await open('/people?id=anna');
    await press('Add a sample');
    area().onFocus();
    await choose(0);
    expect(focused).toEqual(['Add a sample']);
    await press('Add a sample');
    await choose(0);
    expect([offered(), focused]).toEqual([[], ['Add a sample']]);
  });

  test('the user takes the focus out of the list, and it stays there', async () => {
    rust.meetings = [kickoff];
    const work = later<boolean>();
    does.remember_voice = () => work.answer;
    await open('/people?id=anna');
    await press('Add a sample');
    area().onFocus();
    await choose(0);
    area().onBlur({ target: 'a row' });
    await work.finish(false);
    expect([offered(), focused]).toEqual([[], []]);
  });

  test('the first voice of all gives the same offer as in a meeting', async () => {
    rust.meetings = [kickoff];
    does.remember_voice = () => true;
    const names: string[] = [];
    const stop = onFirstVoice((name) => { names.push(name); });
    await open('/people?id=anna');
    await press('Add a sample');
    await choose(0);
    stop();
    expect([names, messages]).toEqual([['Anna'], []]);
  });

  test('says what is missing, and what goes', async () => {
    rust.samples = many(10);
    await open('/people?id=anna');
    await press('Add a sample');
    expect(shown()).toContain('There is no meeting with a recording of Anna without a sample.');
    expect(shown()).not.toContain('The oldest sample goes');
    rust.meetings = [kickoff];
    await emit('voices-changed');
    expect(shown()).not.toContain('There is no meeting with a recording');
    expect(shown()).toContain('The oldest sample goes when you add another.');
    rust.samples = many(9);
    await emit('voices-changed');
    expect(shown()).not.toContain('The oldest sample goes');
  });

  test('says why the meetings could not be loaded', () => quietly(async () => {
    does.get_meetings_for_voice = () => { throw 'The meetings could not be loaded.'; };
    await open('/people?id=anna');
    await press('Add a sample');
    expect(shown()).toContain('The meetings could not be loaded.');
    does = {};
    rust.meetings = [review];
    await press('Try again');
    expect(offered()).toHaveLength(1);
  }));
});

describe('the voices in the list of people', () => {
  /** The button of each row, and what the link says about the voice */
  const voices = () => view!.root.findAllByType('li').map((row) => {
    const play = row.findAllByType('button').map(({ props }) => props['aria-label']).filter((name) => / the voice of /.test(name));
    return [play[0] ?? null, /no voice$/.exec(textOf(row.findByType('a')))?.[0] ?? ''];
  });

  test('nobody has one: then nothing is said about it', async () => {
    await open('/people');
    expect(voices()).toEqual([[null, ''], [null, ''], [null, '']]);
  });

  test('the best sample is played beside the link, and nobody else has a voice', async () => {
    rust.samples = [sample('b1', 'boris'), sample('a1', 'anna'), sample('a2', 'anna')];
    await open('/people');
    expect(voices()).toEqual([['Play the voice of Anna', ''], ['Play the voice of Boris', ''], [null, 'no voice']]);
    expect(view!.root.findAllByType('a').map(({ props }) => props['aria-label'])).toEqual(['Anna, 12 meetings', 'Boris, 1 meeting', 'Maria, no meetings, no voice']);
    expect(view!.root.findAllByType('a').flatMap((link) => link.findAllByType('button'))).toEqual([]);
    await press('Play the voice of Anna');
    expect([calls('get_voice_sound'), heard()]).toEqual([[{ id: 'a1', whole: false }], ['blob:a1-1']]);
    expect(address).toBe('/people');
    // One player for all rows
    await press('Play the voice of Boris');
    expect([heard(), view!.root.findAllByType('audio').length]).toEqual([['blob:b1-2'], 1]);
    expect(voices().map(([name]) => name)).toEqual(['Play the voice of Anna', 'Stop the voice of Boris', null]);
    await press('Stop the voice of Boris');
    expect(heard()).toEqual([]);
  });

  test('a sample that was deleted is not heard any more, and another one has its own sound', async () => {
    rust.samples = [sample('a1', 'anna'), sample('a2', 'anna'), sample('b1', 'boris')];
    await open('/people');
    await press('Play the voice of Anna');
    rust.samples = rust.samples.slice(1);
    await emit('voices-changed');
    expect(heard()).toEqual([]);
    await press('Play the voice of Anna');
    expect(heard()).toEqual(['blob:a2-2']);
    // All voices are deleted in the settings, which are open over the page
    rust.samples = [];
    await emit('voices-changed');
    expect([heard(), voices()]).toEqual([[], [[null, ''], [null, ''], [null, '']]]);
  });

  test('a row that the search takes away is not heard any more', async () => {
    rust.samples = [sample('a1', 'anna')];
    await open('/people');
    await press('Play the voice of Anna');
    const search = (value: string) => act(async () => { view!.root.findByType('input').props.onChange({ target: { value } }); });
    await search('bor');
    expect(heard()).toEqual([]);
    await search('');
    expect(heard()).toEqual([]);
  });

  test('the rows are not drawn again while a recording goes on', async () => {
    let drawn = 0;
    rust.people = [{ ...anna, get meetings() { drawn += 1; return 12; } }, boris];
    rust.samples = [sample('b1', 'boris')];
    let duration = 0;
    does.get_recording_state = () => ({ is_recording: duration > 0, is_paused: false, is_active: true, recording_duration: (duration += 1), active_duration: duration });
    await open('/people');
    await emit('recording-started');
    const before = drawn;
    for (let second = 0; second < 3; second += 1) await pass(500);
    expect(duration).toBeGreaterThan(3);
    expect([before > 0, drawn]).toEqual([true, before]);
  });

  test('nothing is played into a recording', async () => {
    rust.samples = [sample('a1', 'anna'), sample('b1', 'boris')];
    await open('/people');
    await press('Play the voice of Anna');
    await emit('recording-starting');
    expect(heard()).toEqual([]);
    expect(['Anna', 'Boris'].map((name) => { const { disabled, title } = button(`Play the voice of ${name}`).props; return [disabled, title]; })).toEqual([[true, NOT_RECORDED], [true, NOT_RECORDED]]);
    await emit('recording-cancelled');
    await press('Play the voice of Anna');
    expect(heard()).toHaveLength(1);
  });

  test('people are there also if their voices cannot be loaded', () => quietly(async () => {
    does.get_voices = () => { throw 'The voices could not be loaded.'; };
    await open('/people');
    expect(voices()).toHaveLength(3);
    expect([shown().includes('no voice'), messages]).toEqual([false, []]);
  }));
});
