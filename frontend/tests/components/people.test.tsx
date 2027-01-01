import React, { useSyncExternalStore } from 'react';
import { afterAll, afterEach, beforeEach, describe, expect, jest, mock, test } from 'bun:test';
import { act, create, type ReactTestInstance, type ReactTestRenderer } from 'react-test-renderer';
import type { Person, PersonMeeting, Remark } from '../../src/lib/people';

const paths = [
  '@tauri-apps/api/core', 'next/navigation', 'next/link', 'sonner', '../../src/components/ui/dialog', '../../src/components/ui/dropdown-menu',
  '@tauri-apps/api/event', '../../src/contexts/RecordingStateContext',
];
const originals = await Promise.all(paths.map(async (path) => ({ ...await import(path) })));
afterAll(() => { paths.forEach((path, index) => mock.module(path, () => originals[index])); });
const replace = (index: number, parts: object) => mock.module(paths[index], () => ({ ...originals[index], ...parts }));

let answer: (command: string, args: any) => unknown;
/** Whose voices are known. More about them is in voice-samples.test.tsx */
let withVoice: string[];
const voices: Record<string, () => unknown> = {
  get_voices: () => withVoice.map((person_id) => ({ id: `voice-${person_id}`, person_id, meeting_id: null, seconds: 30 })),
  get_person_voices: () => [],
  get_live_dictation: () => null,
};
const invoke = mock(async (command: string, args?: any) => (command in voices ? voices[command]() : answer(command, args)));
replace(0, { invoke });
let tellVoices = () => {};
replace(6, { listen: async (name: string, handler: () => void) => { if (name === 'voices-changed') tellVoices = handler; return () => {}; } });
replace(7, { useRecordingState: () => ({ isRecording: false, status: 'idle' }) });

/** The address of the page. Whoever reads it is drawn again when it changes */
let address = '/people';
const readers = new Set<() => void>();
const go = (next: string) => { address = next; readers.forEach((read) => read()); };
const router = { push: mock(go), replace: mock(go), back: mock(() => {}) };
const subscribe = (read: () => void) => { readers.add(read); return () => { readers.delete(read); }; };
replace(1, {
  usePathname: () => address.split('?')[0],
  useRouter: () => router,
  useSearchParams: () => new URLSearchParams(useSyncExternalStore(subscribe, () => address).split('?')[1]),
});
replace(2, { default: ({ children, prefetch: _prefetch, ...props }: any) => <a {...props}>{children}</a> });
const showError = mock((_text: string, _more?: unknown) => {});
replace(3, { toast: { error: showError } });
// What is closed stays in the page, as it does while it fades out
const Dialog = ({ children }: { open: boolean; children: React.ReactNode }) => children;
const Box = ({ children }: { children: React.ReactNode }) => <div>{children}</div>;
replace(4, { Dialog, DialogContent: Box, DialogDescription: Box, DialogFooter: Box, DialogHeader: Box, DialogTitle: Box });
const Shown = ({ children }: { children: React.ReactNode }) => children;
const Item = ({ onSelect, children }: any) => <button onClick={onSelect}>{children}</button>;
replace(5, { DropdownMenu: Shown, DropdownMenuTrigger: Shown, DropdownMenuContent: Shown, DropdownMenuItem: Item });

const { default: PeoplePage } = await import('../../src/app/people/page');
const { BackButton } = await import('../../src/components/MeetingDetails/MeetingHeader');
const { formatDuration, timeOfDay } = await import('../../src/lib/time');

const NOW = new Date(2026, 11, 30, 12);
const yesterday = new Date(2026, 11, 29, 18, 5).toISOString();
const person = (name: string, meetings: number, last: string | null, seconds = 0): Person => ({ id: `person-${name.toLowerCase()}`, name, meetings, seconds, last });
const anna = person('Anna', 12, yesterday, 12_000);
const boris = person('Boris', 1, new Date(2026, 10, 27, 9).toISOString(), 60);
const maria = person('Maria', 0, null);
const remark = (id: string, text: string, start: number | null = 5): Remark => ({ id, text, start });
const meeting = (id: string, title: string, started: string | null, remarks: Remark[], seconds = 720): PersonMeeting => ({ id, title, started, seconds, remarks });
const weekly = meeting('m1', 'Weekly', yesterday, [remark('l1', 'The plan is ready', 65), remark('l2', 'Budgets come later', 3700)]);
const older = meeting('m2', 'Kickoff', new Date(2025, 5, 2, 10).toISOString(), [remark('l3', 'Hello all')]);

let people: Person[];
let view: ReactTestRenderer | undefined;
const textOf = (node: ReactTestInstance | string): string => (typeof node === 'string' ? node : node.children.map(textOf).join(''));
const shown = () => textOf(view!.root);
const find = (type: string, name: string) => {
  const found = view!.root.findAllByType(type as any).filter((one) => [textOf(one).trim(), one.props['aria-label'], one.props.title].includes(name));
  expect([name, found.length]).toEqual([name, 1]);
  return found[0];
};
const press = (name: string) => act(async () => { find('button', name).props.onClick?.(); });
const pass = (ms: number) => act(async () => { jest.advanceTimersByTime(ms); });
const field = (name: string) => find('input', name).props;
const type = (name: string, text: string) => act(async () => { field(name).onChange({ target: { value: text } }); });
const links = () => view!.root.findAllByType('a').map(({ props }) => props.href);
const isOpen = () => view!.root.findAllByType(Dialog as any).some(({ props }) => props.open);
const submit = () => act(async () => { view!.root.findByType('form').props.onSubmit({ preventDefault() {} }); });
const calls = (command: string) => invoke.mock.calls.filter(([name]) => name === command).map(([, args]) => args);
const open = async (at: string) => {
  address = at;
  await act(async () => { view = create(<PeoplePage />); });
  await pass(0);
};
const close = async () => {
  if (view) await act(async () => view!.unmount());
  view = undefined;
};
/** An item of the menu of a row */
const choose = (item: string, { name }: Person) => act(async () => {
  const row = view!.root.findAllByType('li').find((one) => one.findAllByProps({ 'aria-label': `More actions for ${name}` }).length > 0)!;
  row.findAllByType('button').find((one) => textOf(one).trim() === item)!.props.onClick();
});

beforeEach(() => {
  jest.useFakeTimers({ now: NOW });
  people = [anna, boris, maria];
  withVoice = [];
  answer = (command) => (command === 'get_person_meetings' ? [weekly, older] : people);
  for (const spy of [invoke, showError, router.push, router.replace, router.back]) spy.mockClear();
});
afterEach(async () => {
  await close();
  jest.useRealTimers();
});

describe('the list of people', () => {
  test('says of everybody in how many meetings they were, and when the last one was', async () => {
    await open('/people');
    const rows = view!.root.findAllByType('li').map((row) => row.findByType('a'));
    expect(rows.map(({ props }) => [props.href, props['aria-label']])).toEqual([
      ['/people?id=person-anna', 'Anna, 12 meetings, last yesterday'],
      ['/people?id=person-boris', 'Boris, 1 meeting, last Nov 27'],
      ['/people?id=person-maria', 'Maria, no meetings'],
    ]);
    expect(textOf(rows[0])).toBe('Anna12 meetings, last yesterday');
    find('button', 'More actions for Anna');
  });

  test('leaves out a date that nobody knows', async () => {
    people = [person('Anna', 3, null)];
    await open('/people');
    expect(textOf(view!.root.findByType('a'))).toBe('Anna3 meetings');
  });

  test('finds a name without regard to case, and keeps the search while a person is open', async () => {
    await open('/people');
    await type('Search people', ' OR');
    expect(links()).toEqual(['/people?id=person-boris']);
    await type('Search people', 'xyz');
    expect(links()).toEqual([]);
    expect(shown()).toContain('Nobody found for “xyz”');
    await type('Search people', 'an');
    await act(async () => go('/people?id=person-anna'));
    await act(async () => go('/people'));
    expect(field('Search people').value).toBe('an');
    expect(links()).toEqual(['/people?id=person-anna']);
  });

  test('says how people get there while it is empty', async () => {
    people = [];
    await open('/people');
    expect(shown()).toContain('Give a speaker of a meeting a name, and the person appears here.');
    expect(view!.root.findAllByType('input')).toHaveLength(0);
  });

  test('can be loaded again after an error', async () => {
    answer = () => { throw 'The people could not be loaded.'; };
    await open('/people');
    expect(shown()).toContain('The people could not be loaded.');
    answer = () => people;
    await press('Try again');
    expect(links()).toHaveLength(3);
  });
});

describe('the menu of a person', () => {
  test('a new name is saved once, also while the dialog fades out', async () => {
    await open('/people');
    await choose('Rename', boris);
    expect(shown()).toContain('Summaries that are written already keep the old name.');
    expect(field('Name').value).toBe('Boris');
    let finish!: (people: Person[]) => void;
    answer = () => new Promise((done) => { finish = done; });
    await type('Name', ' Borys ');
    await submit();
    await submit();
    await act(async () => finish([anna, { ...boris, name: 'Borys' }, maria]));
    expect(isOpen()).toBe(false);
    await submit();
    expect(calls('rename_person')).toEqual([{ id: 'person-boris', name: 'Borys' }]);
    expect(links()).toHaveLength(3);
    find('button', 'More actions for Borys');
    // The same person again
    answer = () => people;
    await choose('Rename', { ...boris, name: 'Borys' });
    expect([isOpen(), field('Name').value]).toEqual([true, 'Borys']);
  });

  test('two clicks before the next render are one answer', async () => {
    await open('/people');
    await choose('Rename', boris);
    await type('Name', 'Borys');
    const save = view!.root.findByType('form').props.onSubmit;
    await act(async () => {
      for (let click = 0; click < 2; click += 1) save({ preventDefault() {} });
      // The answer is there, and the dialog is still drawn as before
      for (let turn = 0; turn < 20; turn += 1) await Promise.resolve();
      save({ preventDefault() {} });
    });
    expect(calls('rename_person')).toHaveLength(1);
    expect(isOpen()).toBe(false);
  });

  test('the buttons wait while another answer is running', async () => {
    people = [anna, boris, maria];
    await open('/people');
    await choose('Rename', boris);
    let finish!: (people: Person[]) => void;
    answer = () => new Promise((done) => { finish = done; });
    await type('Name', 'Borys');
    expect(find('button', 'Save').props.disabled).toBe(false);
    await submit();
    expect(find('button', 'Save').props.disabled).toBe(true);
    // The same is true for the next question
    await press('Cancel');
    await choose('Rename', anna);
    expect(find('button', 'Save').props.disabled).toBe(true);
    await choose('Same person as...', anna);
    await act(async () => { view!.root.findAllByProps({ type: 'radio' })[0].props.onChange(); });
    expect(find('button', 'Put both together').props.disabled).toBe(true);
    await choose('Delete', maria);
    const remove = () => view!.root.findAllByType('button').filter((one) => textOf(one).trim() === 'Delete').at(-1)!.props;
    expect(remove().disabled).toBe(true);
    await act(async () => finish(people));
    expect([isOpen(), remove().disabled]).toEqual([true, false]);
  });

  test('a name that did not change closes the dialog, and one of nobody cannot be saved', async () => {
    await open('/people');
    await choose('Rename', boris);
    for (const [name, reason] of [['  ', 'A person needs a name.'], ['You', '“You” cannot be the name of a person.'], [' Speaker 2', '“Speaker 2” cannot be the name of a person.']]) {
      await type('Name', name);
      expect(shown()).toContain(reason);
      expect(find('button', 'Save').props.disabled).toBe(true);
      await submit();
      expect(isOpen()).toBe(true);
    }
    await type('Name', 'Boris ');
    await submit();
    expect(isOpen()).toBe(false);
    expect(calls('rename_person')).toEqual([]);
    // Other capitals are another name
    await choose('Rename', boris);
    await type('Name', 'BORIS');
    await submit();
    expect(calls('rename_person')).toEqual([{ id: 'person-boris', name: 'BORIS' }]);
  });

  test('the name of somebody else is allowed, and it says so before', async () => {
    await open('/people');
    await choose('Rename', boris);
    expect(shown()).not.toContain('There is another');
    await type('Name', 'anna');
    expect(shown()).toContain('There is another Anna already. If they are one person, choose “Same person as...” instead.');
    await submit();
    expect(calls('rename_person')).toEqual([{ id: 'person-boris', name: 'anna' }]);
  });

  test('what did not work stays in the dialog, and can be tried again', async () => {
    await open('/people');
    await choose('Rename', boris);
    await type('Name', 'Borys');
    answer = (command) => { if (command === 'rename_person') throw 'The database is locked.'; return people; };
    await submit();
    expect([isOpen(), field('Name').value]).toEqual([true, 'Borys']);
    expect(showError.mock.calls).toEqual([['The database is locked', {}]]);
    answer = () => people;
    await submit();
    expect(isOpen()).toBe(false);
    expect(calls('rename_person')).toHaveLength(2);
    // There is nothing to rename any more
    await choose('Rename', boris);
    answer = (command) => { if (command === 'rename_person') throw 'This person is not in the catalogue any more.'; return [anna, maria]; };
    await type('Name', 'Borys');
    await submit();
    expect(isOpen()).toBe(false);
  });

  test('an answer that comes late closes no other dialog', async () => {
    await open('/people');
    await choose('Rename', boris);
    let finish!: (people: Person[]) => void;
    answer = () => new Promise((done) => { finish = done; });
    await type('Name', 'Borys');
    await submit();
    await press('Cancel');
    expect(isOpen()).toBe(false);
    await choose('Rename', anna);
    await act(async () => finish(people));
    expect([isOpen(), field('Name').value]).toEqual([true, 'Anna']);
  });

  test('whoever is the same person as another one becomes that one, after it was said', async () => {
    const other = { ...anna, id: 'person-other', meetings: 2, last: null };
    people = [anna, boris, other];
    await open('/people');
    await choose('Same person as...', boris);
    const offered = () => view!.root.findAllByProps({ type: 'radio' }).map(({ parent }) => textOf(parent!));
    // Namesakes are told apart by their meetings
    expect(offered()).toEqual(['Anna12 meetings, last yesterday', 'Anna2 meetings']);
    await type('Find a person', 'x');
    expect(offered()).toEqual([]);
    expect(shown()).toContain('Nobody found');
    await type('Find a person', 'AN');
    expect(offered()).toHaveLength(2);
    expect(find('button', 'Put both together').props.disabled).toBe(true);
    await submit();
    expect(calls('merge_people')).toEqual([]);

    const pick = (index: number) => act(async () => { view!.root.findAllByProps({ type: 'radio' })[index].props.onChange(); });
    await pick(1);
    expect(shown()).toContain('Boris becomes Anna in all meetings. This cannot be undone.');
    // Nobody is chosen who cannot be seen
    await type('Find a person', 'x');
    expect(shown()).not.toContain('This cannot be undone.');
    expect(find('button', 'Put both together').props.disabled).toBe(true);
    await type('Find a person', '');
    let finish!: (people: Person[]) => void;
    answer = () => new Promise((done) => { finish = done; });
    await submit();
    await submit();
    await act(async () => finish([anna, { ...other, meetings: 3 }]));
    await submit();
    expect(calls('merge_people')).toEqual([{ fromId: 'person-boris', intoId: 'person-other' }]);
    expect(isOpen()).toBe(false);
    expect(links()).toEqual(['/people?id=person-anna', '/people?id=person-other']);

    await choose('Same person as...', other);
    await pick(0);
    expect(shown()).toContain('Both become one person, Anna, in all meetings. This cannot be undone.');
  });

  test('says what happens to the samples of a voice, but only if there are some', async () => {
    withVoice = [boris.id];
    await open('/people');
    const about = async (one: Person) => {
      await choose('Delete', one);
      const text = shown();
      await press('Cancel');
      return text;
    };
    expect(await about(boris)).toContain('Delete “Boris” from the people? The name stays in the meetings. The samples of the voice are deleted too. This cannot be undone.');
    expect(await about(maria)).toContain('Delete “Maria” from the people? The name stays in the meetings. This cannot be undone.');

    const joined = async (from: Person, index: number) => {
      await choose('Same person as...', from);
      await act(async () => { view!.root.findAllByProps({ type: 'radio' })[index].props.onChange(); });
      const text = shown();
      await press('Cancel');
      return text;
    };
    // Whoever of the two has them
    expect(await joined(boris, 0)).toContain('Boris becomes Anna in all meetings. The samples of the voice stay. This cannot be undone.');
    expect(await joined(maria, 1)).toContain('Maria becomes Boris in all meetings. The samples of the voice stay. This cannot be undone.');
    expect(await joined(maria, 0)).toContain('Maria becomes Anna in all meetings. This cannot be undone.');
    withVoice = [anna.id, boris.id];
    await act(async () => tellVoices());
    expect(await joined(boris, 0)).toContain('Boris becomes Anna in all meetings. The samples of both voices stay, at most 10. This cannot be undone.');
  });

  test('a sample that is saved while the question is open is named too', async () => {
    await open('/people');
    await choose('Delete', boris);
    expect(shown()).not.toContain('The samples of the voice');
    withVoice = [boris.id];
    await act(async () => tellVoices());
    expect(shown()).toContain('The samples of the voice are deleted too.');
  });

  test('the text about the samples stays while the dialog fades out', async () => {
    withVoice = [anna.id, boris.id];
    await open('/people');
    // As in Rust, the event comes before the answer
    answer = (command) => { if (command === 'get_people') return people; withVoice = [anna.id]; tellVoices(); return [anna, maria]; };
    await choose('Same person as...', boris);
    await act(async () => { view!.root.findAllByProps({ type: 'radio' })[0].props.onChange(); });
    await submit();
    expect([isOpen(), shown().includes('The samples of both voices stay, at most 10.')]).toEqual([false, true]);
    answer = (command) => { if (command === 'get_people') return people; withVoice = []; tellVoices(); return [maria]; };
    await choose('Delete', anna);
    await act(async () => { view!.root.findAllByType('button').filter((one) => textOf(one).trim() === 'Delete').at(-1)!.props.onClick(); });
    expect([isOpen(), shown().includes('The samples of the voice are deleted too.')]).toEqual([false, true]);
  });

  test('with only one person there is nobody to choose', async () => {
    people = [anna];
    await open('/people');
    await choose('Same person as...', anna);
    expect(shown()).toContain('There is nobody else yet.');
    await type('Find a person', 'x');
    expect(shown()).toContain('There is nobody else yet.');
    expect(shown()).not.toContain('Nobody found');
  });

  test('deleting asks first, happens once, and an error keeps the question', async () => {
    await open('/people');
    await choose('Delete', boris);
    expect(shown()).toContain('Delete “Boris” from the people? The name stays in the meetings.');
    await press('Cancel');
    const confirm = () => act(async () => { view!.root.findAllByProps({ children: 'Delete' }).find((one) => one.type === 'button')!.props.onClick(); });
    await confirm();
    expect([isOpen(), calls('delete_person')]).toEqual([false, []]);

    await choose('Delete', boris);
    answer = (command) => { if (command === 'delete_person') throw 'The person could not be deleted.'; return people; };
    await confirm();
    expect(isOpen()).toBe(true);
    expect(showError).toHaveBeenCalledTimes(1);
    answer = () => [anna, maria];
    await confirm();
    await confirm();
    expect(isOpen()).toBe(false);
    expect(calls('delete_person')).toEqual([{ id: 'person-boris' }, { id: 'person-boris' }]);
    expect(links()).toEqual(['/people?id=person-anna', '/people?id=person-maria']);
    expect(router.replace).not.toHaveBeenCalled();
  });
});

describe('the page of a person', () => {
  /** Of the meetings */
  const headings = () => view!.root.findAllByType('h2').map(textOf).filter((heading) => heading !== 'Voice');
  const rows = () => view!.root.findAllByType('a').filter(({ props }) => props.href.startsWith('/meeting-details')).map((row) => [props(row).href, textOf(row)]);
  const props = (one: ReactTestInstance) => one.props;
  const marked = () => view!.root.findAllByType('mark').map(textOf);
  const SEARCH = 'Search what Anna said';

  test('has the facts, and what was said, by meeting', async () => {
    await open('/people?id=person-anna');
    expect(textOf(view!.root.findByType('h1'))).toBe('Anna');
    expect(shown()).toContain('12 meetings · spoke for 3 h 20 min · last yesterday');
    expect(calls('get_person_meetings')).toEqual([{ id: 'person-anna', query: '' }]);
    const time = (date: string) => timeOfDay(new Date(date));
    expect(headings()).toEqual([`WeeklyYesterday, ${time(yesterday)} · spoke for 12 min`, `KickoffJun 2, 2025, ${time(older.started!)} · spoke for 12 min`]);
    expect(rows()).toEqual([
      ['/meeting-details?id=m1&line=l1', `${formatDuration(65)}The plan is ready`],
      ['/meeting-details?id=m1&line=l2', `${formatDuration(3700)}Budgets come later`],
      ['/meeting-details?id=m2&line=l3', '00:05Hello all'],
    ]);
    expect(find('a', 'Back to people').props.href).toBe('/people');
  });

  test('shows remarks without a time, and meetings without a date or a title', async () => {
    answer = (command) => (command === 'get_people' ? people : [meeting('m3', ' ', null, [remark('l4', 'Imported', null)], 0)]);
    await open('/people?id=person-anna');
    expect(headings()).toEqual(['Unknown date']);
    expect(rows()).toEqual([['/meeting-details?id=m3&line=l4', 'Imported']]);
  });

  test('has a text of its own for somebody who said nothing', async () => {
    answer = (command) => (command === 'get_people' ? people : []);
    await open('/people?id=person-maria');
    expect(shown()).toContain('Nothing said yetWhat Maria says in a meeting appears here.');
    expect(shown()).not.toContain('Nobody said that');
    expect(view!.root.findAllByType('input')).toHaveLength(0);
  });

  test('the search waits for a pause, keeps the last result meanwhile and ignores late answers', async () => {
    await open('/people?id=person-anna');
    const waiting = new Map<string, (found: PersonMeeting[]) => void>();
    answer = (_command, { query }) => new Promise((done) => { waiting.set(query, done); });
    await type(SEARCH, 'b');
    await pass(199);
    await type(SEARCH, 'budget');
    await pass(199);
    expect(calls('get_person_meetings')).toHaveLength(1);
    await pass(1);
    expect(calls('get_person_meetings')[1]).toEqual({ id: 'person-anna', query: 'budget' });
    expect(rows()).toHaveLength(3);
    await type(SEARCH, 'budget later ');
    await pass(200);
    const found = [{ ...weekly, remarks: [weekly.remarks[1]] }];
    await act(async () => waiting.get('budget later')!(found));
    await act(async () => waiting.get('budget')!([older]));
    expect(rows().map(([href]) => href)).toEqual(['/meeting-details?id=m1&line=l2']);
    // In any order, and in the form in which it was said
    expect(marked()).toEqual(['Budgets', 'later']);
    // Of the person, not of the search
    expect(shown()).toContain('12 meetings · spoke for 3 h 20 min · last yesterday');

    await type(SEARCH, 'xyz');
    await pass(200);
    expect(shown()).not.toContain('Nobody said that');
    await act(async () => waiting.get('xyz')!([]));
    expect(shown()).toContain('Nobody said that');
    await type(SEARCH, '');
    await pass(200);
    await act(async () => waiting.get('')!([weekly, older]));
    expect(rows()).toHaveLength(3);
  });

  test('a search that failed can be tried again', async () => {
    await open('/people?id=person-anna');
    const before = answer;
    answer = () => { throw 'The meetings of this person could not be loaded.'; };
    await type(SEARCH, 'plan');
    await pass(200);
    expect(shown()).toContain('The meetings of this person could not be loaded.');
    answer = before;
    await press('Try again');
    await pass(200);
    expect(rows()).toHaveLength(3);
  });

  test('shows 20 remarks of a meeting, and all of them only if the user wants them', async () => {
    const many = (id: string, count: number) => meeting(id, id, yesterday, Array.from({ length: count }, (_, index) => remark(`${id}-${index}`, 'Again')));
    answer = (command) => (command === 'get_people' ? people : [many('a', 340), many('b', 20), many('c', 21)]);
    await open('/people?id=person-anna');
    expect(rows()).toHaveLength(60);
    await press('Show all 340');
    expect(rows()).toHaveLength(340 + 20 + 20);
    expect(shown()).not.toContain('Show all 340');
    find('button', 'Show all 21');
    await type(SEARCH, 'again');
    await pass(200);
    expect(rows()).toHaveLength(60);
  });

  test('the focus goes on to the first remark that Show all has added', async () => {
    const focused: string[] = [];
    // The list of remarks as far as the page knows it
    const createNodeMock = ({ type }: React.ReactElement) => (type !== 'ul' ? null : {
      querySelectorAll: () => rows().map(([href]) => ({ focus: () => { focused.push(href); } })),
    });
    answer = (command) => (command === 'get_people' ? people : [meeting('a', 'Weekly', yesterday, Array.from({ length: 25 }, (_, index) => remark(`l${index}`, 'Again')))]);
    address = '/people?id=person-anna';
    await act(async () => { view = create(<PeoplePage />, { createNodeMock }); });
    await pass(0);
    expect(focused).toEqual([]);
    await press('Show all 25');
    expect(focused).toEqual(['/meeting-details?id=a&line=l20']);
    await type(SEARCH, 'again');
    await pass(200);
    expect(focused).toHaveLength(1);
  });

  test('Show more does not draw the meetings before again', async () => {
    let drawn = 0;
    const first = { ...weekly, get title() { drawn += 1; return 'Weekly'; } };
    const others = Array.from({ length: 40 }, (_, index) => meeting(`o${index}`, 'Weekly', yesterday, [remark(`o${index}-0`, 'Hello')]));
    answer = (command) => (command === 'get_people' ? people : [first, ...others]);
    await open('/people?id=person-anna');
    const before = drawn;
    await press('Show more');
    expect(headings()).toHaveLength(41);
    expect(drawn).toBe(before);
  });

  test('puts only some of very many meetings into the page', async () => {
    const all = Array.from({ length: 70 }, (_, index) => meeting(`m${index}`, 'Weekly', yesterday, [remark(`l${index}`, 'Hello')]));
    answer = (command) => (command === 'get_people' ? people : all);
    await open('/people?id=person-anna');
    expect(headings()).toHaveLength(30);
    await press('Show more');
    await press('Show more');
    expect(headings()).toHaveLength(70);
    expect(shown()).not.toContain('Show more');
  });

  test('typing does not draw the remarks again', async () => {
    let drawn = 0;
    const counted = { ...weekly, get title() { drawn += 1; return 'Weekly'; } };
    answer = (command) => (command === 'get_people' ? people : [counted]);
    await open('/people?id=person-anna');
    const before = drawn;
    expect(before).toBeGreaterThan(0);
    await type(SEARCH, 'p');
    await type(SEARCH, 'pl');
    expect(drawn).toBe(before);
  });

  test('somebody who does not exist any more leads to the list', async () => {
    await open('/people?id=person-gone');
    expect(router.replace.mock.calls).toEqual([['/people']]);
    expect(links()).toHaveLength(3);
  });

  test('a new name is shown at once, and deleting leads to the list', async () => {
    await open('/people?id=person-anna');
    await press('Rename');
    await type('Name', 'Hanna');
    answer = () => [{ ...anna, name: 'Hanna' }, boris];
    await submit();
    expect(textOf(view!.root.findByType('h1'))).toBe('Hanna');
    expect(router.replace).not.toHaveBeenCalled();
    answer = () => [boris];
    // The item of the menu, and then the button of the question
    await act(async () => { view!.root.findAllByType('button').find((one) => textOf(one).trim() === 'Delete')!.props.onClick(); });
    await act(async () => { view!.root.findAllByType('button').filter((one) => textOf(one).trim() === 'Delete').at(-1)!.props.onClick(); });
    expect(router.replace.mock.calls).toEqual([['/people']]);
    expect(links()).toEqual(['/people?id=person-boris']);
  });

  test('whoever was put together with somebody else goes on as that person', async () => {
    await open('/people?id=person-anna');
    await press('Same person as...');
    await act(async () => { view!.root.findAllByProps({ type: 'radio' })[0].props.onChange(); });
    answer = (command) => (command === 'get_person_meetings' ? [older] : [{ ...boris, meetings: 13 }, maria]);
    await submit();
    await pass(0);
    expect(router.replace.mock.calls).toEqual([['/people?id=person-boris']]);
    expect(isOpen()).toBe(false);
    expect(textOf(view!.root.findByType('h1'))).toBe('Boris');
    expect(rows().map(([href]) => href)).toEqual(['/meeting-details?id=m2&line=l3']);
  });

  test('back from a meeting it has the search and the place from before, once', async () => {
    const scrolledTo: string[] = [];
    const originalDocument = globalThis.document;
    globalThis.document = { getElementById: (id: string) => ({ scrollIntoView: () => { scrolledTo.push(id); } }) } as any;
    try {
      const long = meeting('m9', 'Long', yesterday, Array.from({ length: 50 }, (_, index) => remark(`x${index}`, 'Plan')));
      answer = (command) => (command === 'get_people' ? people : [...Array.from({ length: 40 }, (_, index) => ({ ...weekly, id: `w${index}` })), long]);
      await open('/people?id=person-anna');
      await type(SEARCH, 'plan');
      await pass(200);
      await press('Show more');
      await press('Show all 50');
      expect(scrolledTo).toEqual([]);
      const row = view!.root.findAllByType('a').find(({ props }) => props.href === '/meeting-details?id=m9&line=x44')!;
      await act(async () => row.props.onClick());
      await close();

      invoke.mockClear();
      await open('/people?id=person-anna');
      expect(calls('get_person_meetings')).toEqual([{ id: 'person-anna', query: 'plan' }]);
      expect(field(SEARCH).value).toBe('plan');
      expect(rows().map(([href]) => href)).toContain('/meeting-details?id=m9&line=x44');
      expect(scrolledTo).toEqual(['x44']);
      // Another search begins with a few remarks again
      await type(SEARCH, 'plans');
      await pass(200);
      find('button', 'Show more');
      await press('Show more');
      find('button', 'Show all 50');
      // And so does the same one again: the user has left the old place
      await type(SEARCH, 'plan');
      await pass(200);
      find('button', 'Show more');
      await press('Show more');
      find('button', 'Show all 50');
      expect(scrolledTo).toEqual(['x44']);
      await close();
      await open('/people?id=person-anna');
      expect(field(SEARCH).value).toBe('');
      expect(scrolledTo).toEqual(['x44']);
    } finally {
      globalThis.document = originalDocument;
    }
  });
});

describe('the way back from a meeting', () => {
  const originalDocument = globalThis.document;
  const scrolledTo: string[] = [];
  beforeEach(() => {
    scrolledTo.length = 0;
    globalThis.document = { getElementById: (id: string) => ({ scrollIntoView: () => { scrolledTo.push(id); } }) } as any;
  });
  afterEach(() => { globalThis.document = originalDocument; });
  /** Opens the meeting at this remark and comes back to the page */
  const leaveAt = async (href: string) => {
    await act(async () => view!.root.findAllByType('a').find(({ props }) => props.href === href)!.props.onClick());
    await close();
  };
  const HELLO = '/meeting-details?id=m2&line=l3';

  test('has no place any more if the user searches before the first answer', async () => {
    await open('/people?id=person-anna');
    await leaveAt(HELLO);
    const waiting = new Map<string, (found: PersonMeeting[]) => void>();
    answer = (command, { query } = {}) => (command === 'get_people' ? people : new Promise((done) => { waiting.set(query, done); }));
    await open('/people?id=person-anna');
    await type('Search what Anna said', 'plan');
    await pass(200);
    await act(async () => waiting.get('plan')!([weekly, older]));
    expect(scrolledTo).toEqual([]);
  });

  test('keeps the place if the first answer is an error', async () => {
    await open('/people?id=person-anna');
    await leaveAt(HELLO);
    answer = (command) => { if (command === 'get_people') return people; throw 'The meetings of this person could not be loaded.'; };
    await open('/people?id=person-anna');
    expect(scrolledTo).toEqual([]);
    answer = (command) => (command === 'get_people' ? people : [weekly, older]);
    await press('Try again');
    await pass(200);
    expect(scrolledTo).toEqual(['l3']);
  });
});

test('a meeting that was opened from the page of a person goes back to it', async () => {
  await act(async () => { view = create(<BackButton isFromPerson />); });
  await press('Back');
  expect(router.back).toHaveBeenCalledTimes(1);
  await act(async () => { view!.update(<BackButton isFromPerson={false} />); });
  expect(find('a', 'Back to meetings').props.href).toBe('/meetings');
});
