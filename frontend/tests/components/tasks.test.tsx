import React from 'react';
import { afterAll, afterEach, beforeEach, describe, expect, jest, mock, test } from 'bun:test';
import { act, create, type ReactTestInstance, type ReactTestRenderer } from 'react-test-renderer';
import type { Person } from '../../src/lib/people';
import type { Task, TaskSearch } from '../../src/lib/tasks';

const ui = '../../src/components/ui';
const paths = [
  '@tauri-apps/api/core', '@tauri-apps/api/event', 'next/link', 'sonner', `${ui}/dropdown-menu`, `${ui}/popover`, `${ui}/command`, `${ui}/tabs`,
  '../../src/contexts/SettingsContext', '../../src/hooks/usePlatform',
];
const originals = await Promise.all(paths.map(async (path) => ({ ...await import(path) })));
afterAll(() => { paths.forEach((path, index) => mock.module(path, () => originals[index])); });
const replace = (index: number, parts: object) => mock.module(paths[index], () => ({ ...originals[index], ...parts }));

const invoke = mock(async (command: string, args?: any) => answers[command](args));
replace(0, { invoke });
const tellers = new Map<string, Set<(event: { payload: unknown }) => void>>();
replace(1, { listen: async (name: string, handler: (event: { payload: unknown }) => void) => {
  tellers.set(name, (tellers.get(name) ?? new Set()).add(handler));
  return () => { tellers.get(name)!.delete(handler); };
} });
const tell = (name: string, payload: unknown) => tellers.get(name)?.forEach((handler) => handler({ payload }));
replace(2, { default: ({ children, prefetch: _prefetch, ...props }: any) => <a {...props}>{children}</a> });
const say = { error: mock((_text: string, _more?: unknown) => {}), info: mock((_text: string, _more?: any) => {}) };
replace(3, { toast: say });

// Menus and windows are always there, with a button for each item. The real ones need a browser
const Shown = ({ children }: any) => children ?? null;
const Item = ({ onSelect, disabled, children }: any) => <button disabled={disabled} onClick={onSelect}>{children}</button>;
replace(4, { DropdownMenu: Shown, DropdownMenuTrigger: Shown, DropdownMenuItem: Item, DropdownMenuContent: ({ children, onCloseAutoFocus }: any) => (
  <div data-menu onBlur={onCloseAutoFocus}>{children}</div>
) });
replace(5, { Popover: ({ open, onOpenChange, children }: any) => <section data-open={open} onToggle={onOpenChange}>{children}</section>, PopoverTrigger: Shown, PopoverAnchor: Shown,
  PopoverContent: ({ children, 'aria-label': label }: any) => <div data-window={label}>{children}</div> });
replace(6, {
  Command: Shown, CommandList: Shown, CommandGroup: ({ heading, children }: any) => <div data-group={heading}>{children}</div>, CommandEmpty: () => null, CommandItem: Item,
  CommandInput: ({ value, onValueChange, ...props }: any) => <input {...props} value={value} onChange={(event) => onValueChange(event.target.value)} />,
});
let changeTab: (tab: string) => void;
replace(7, {
  Tabs: ({ value, onValueChange, children }: any) => { changeTab = onValueChange; return <div data-tab={value}>{children}</div>; },
  TabsList: () => null, TabsContent: Shown,
});
let section: string | null = null;
const openSettings = mock((_section: string) => {});
replace(8, { useSettings: () => ({ section, openSettings }) });
let platform = 'macos';
replace(9, { usePlatform: () => platform });

const { default: TasksPage } = await import('../../src/app/tasks/page');
const { DueTasks } = await import('../../src/app/_components/DueTasks');
const { PersonTasks } = await import('../../src/components/People/PersonTasks');
const { SummaryTasks } = await import('../../src/components/MeetingDetails/SummaryTasks');
const { TasksPanel, TasksToolbar } = await import('../../src/components/MeetingDetails/TasksPanel');
const { KeepsFocus } = await import('../../src/components/Tasks/TaskList');
const { FindTasksRow } = await import('../../src/components/Settings/FindTasksRow');
const { TasksProvider, useMeetingTasks } = await import('../../src/contexts/TasksContext');

/** A Wednesday */
const NOW = new Date(2026, 11, 30, 12);
const you = { name: 'You', is_user: true, person_id: null };
const anna = { name: 'Anna', is_user: false, person_id: 'anna' };
const weekly = { id: 'm', title: 'Weekly', started: '2026-12-29T18:05:00+03:00' };
const task = (id: string, more: Partial<Task> = {}): Task => ({
  id, text: `Task ${id}`, owner: you, for_whom: null, due_on: null, due_words: null, state: 'open', done_at: null, created_at: '2026-12-29T10:00:00Z',
  is_in_reminders: false, meeting: weekly, said_at: 312, line_id: `line-${id}`, quote: 'I will do it', ...more,
});

let tasks: Task[];
let search: TaskSearch;
let findsTasks: boolean;
/** As Rust does it: the event comes before the answer */
const answerWith = (id: string, change: Partial<Task>) => {
  tasks = tasks.map((one) => (one.id === id ? { ...one, ...change } : one));
  tell('tasks-changed', { meeting_id: 'm' });
  return tasks.find((one) => one.id === id)!;
};
const shownTasks = () => tasks.filter(({ state }) => state !== 'removed');
let answers: Record<string, (args: any) => unknown>;
const people = [anna, { ...anna, name: 'Boris', person_id: 'boris' }].map(({ name, person_id }): Person => ({ id: person_id, name, meetings: 2, seconds: 1, last: null }));

let view: ReactTestRenderer | undefined;
const textOf = (node: ReactTestInstance | string): string => (typeof node === 'string' ? node : node.children.map(textOf).join(''));
const shown = () => textOf(view!.root);
const isCalled = (one: ReactTestInstance, name: string) => [textOf(one).trim(), one.props['aria-label'], one.props.title].includes(name);
const all = (type: string, name: string, root = view!.root) => root.findAllByType(type as any).filter((one) => isCalled(one, name));
const find = (type: string, name: string, root = view!.root) => {
  const found = all(type, name, root);
  expect([name, found.length]).toEqual([name, 1]);
  return found[0];
};
const press = (name: string, root?: ReactTestInstance) => act(async () => { find('button', name, root).props.onClick?.(); });
const row = (id: string) => view!.root.findByProps({ id });
/** The texts of the rows under each title */
const groups = () => view!.root.findAll(({ type }) => type === 'h2' || type === 'h3').map((title) => [
  textOf(title), ...title.parent!.findAllByType('li').map((one) => one.findByProps({ type: 'checkbox' }).props['aria-label']),
]);
const tick = (id: string) => act(async () => { row(id).findByProps({ type: 'checkbox' }).props.onChange(); });
const day = (id: string) => textOf(row(id).findAllByType('button').find(({ props }) => String(props.title).startsWith('Said') || props.title === 'Change the day')!);
const type = (field: ReactTestInstance, value: string) => act(async () => { field.props.onChange({ target: { value } }); });
const calls = (command: string) => invoke.mock.calls.filter(([name]) => name === command).map(([, args]) => args);
const show = (page: React.ReactNode) => act(async () => { view = create(<TasksProvider>{page}</TasksProvider>); });
const leave = async () => {
  await act(async () => view?.unmount());
  view = undefined;
};
const goTo = (tab: string) => act(async () => changeTab(tab));

const globals = ['window', 'document'].map((name) => [name, Object.getOwnPropertyDescriptor(globalThis, name)] as const);
const scrolledTo: string[] = [];
/** What the document tells */
const inFront = new EventTarget();
beforeEach(() => {
  jest.useFakeTimers({ now: NOW });
  Object.defineProperty(globalThis, 'window', { configurable: true, value: new EventTarget() });
  Object.defineProperty(globalThis, 'document', { configurable: true, value: {
    addEventListener: (name: string, handler: () => void) => { inFront.addEventListener(name, handler); },
    removeEventListener: (name: string, handler: () => void) => { inFront.removeEventListener(name, handler); },
    getElementById: (id: string) => ({ scrollIntoView: () => { scrolledTo.push(id); } }),
  } });
  [tasks, search, findsTasks, section, platform] = [[], { state: 'done', error: null, ended_at: '' }, true, null, 'macos'];
  answers = {
    get_tasks: shownTasks,
    get_meeting_tasks: () => ({ tasks: shownTasks(), search }),
    get_people: () => people,
    get_meeting_speakers: () => [['spk_0', 'You', null], ['spk_1', null, null], ['spk_2', 'Anna', 'anna']].map(([key, name, person_id]) => ({ key, name, person_id, seconds: 1 })),
    get_task_settings: () => ({ finds_tasks: findsTasks }),
    set_task_settings: ({ settings }) => { findsTasks = settings.finds_tasks; },
    set_task_state: ({ id, state }) => answerWith(id, { state, done_at: state === 'done' ? NOW.toISOString() : null }),
    change_task: ({ id, text, owner, dueOn }) => answerWith(id, {
      ...(text && { text }), ...(dueOn !== undefined && { due_on: dueOn, due_words: null }), ...(owner && { owner: owner.kind === 'user' ? you : { ...anna, name: owner.name ?? 'Anna' } }),
    }),
    add_task: ({ text }) => { tasks = [task('new', { text, meeting: null, line_id: null }), ...tasks]; tell('tasks-changed', { meeting_id: null }); return tasks[0]; },
    add_task_to_reminders: ({ id }) => answerWith(id, { is_in_reminders: true }),
    find_tasks: () => null, stop_finding_tasks: () => null,
  };
  for (const spy of [invoke, say.error, say.info, openSettings]) spy.mockClear();
  scrolledTo.length = 0;
});
afterEach(async () => {
  await leave();
  jest.useRealTimers();
  for (const [name, original] of globals) {
    if (original) Object.defineProperty(globalThis, name, original);
    else Reflect.deleteProperty(globalThis, name);
  }
});

describe('the list of tasks', () => {
  test('has those of the user by day, those of others by name, and what is done', async () => {
    tasks = [
      task('1'), task('2', { due_on: '2026-12-29' }), task('3', { due_on: '2026-12-30' }), task('4', { owner: anna }), task('5', { owner: null }),
      task('6', { state: 'done', done_at: NOW.toISOString(), owner: anna }),
    ];
    await show(<TasksPage />);
    expect(groups()).toEqual([['Overdue', 'Task 2'], ['Today', 'Task 3'], ['No date', 'Task 1']]);
    await goTo('others');
    expect(groups()).toEqual([['Anna', 'Task 4'], ['Nobody yet', 'Task 5']]);
    expect(find('a', 'Anna').props.href).toBe('/people?id=anna');
    await goTo('done');
    expect(groups()).toEqual([['Today', 'Task 6']]);
    // There the name is nowhere else
    expect(textOf(row('6'))).toContain('Anna · ');
  });

  test('a task that is ticked off stays in its place until the tab changes, and a wrong click can be taken back', async () => {
    tasks = [task('1', { due_on: '2026-12-29' }), task('2', { due_on: '2026-12-29' })];
    await show(<TasksPage />);
    await tick('1');
    const isStruck = () => String(all('button', 'Change the text', row('1'))[0].props.className).includes('line-through');
    expect([groups(), isStruck(), row('1').findByProps({ type: 'checkbox' }).props.checked]).toEqual([[['Overdue', 'Task 1', 'Task 2']], true, true]);
    await tick('1');
    expect([groups(), isStruck()]).toEqual([[['Overdue', 'Task 1', 'Task 2']], false]);
    await tick('1');
    expect(calls('set_task_state').map(({ state }) => state)).toEqual(['done', 'open', 'done']);
    await goTo('others');
    await goTo('mine');
    expect(groups()).toEqual([['Overdue', 'Task 2']]);
    // The same the other way round
    await goTo('done');
    await tick('1');
    expect([tasks[0].state, groups()]).toEqual(['open', [['Today', 'Task 1']]]);
    await goTo('mine');
    expect(groups()).toEqual([['Overdue', 'Task 1', 'Task 2']]);
  });

  test('the search finds names and titles too, and adds nothing meanwhile', async () => {
    tasks = [task('1', { for_whom: anna }), task('2', { meeting: { ...weekly, title: 'Budget' } }), task('3')];
    await show(<TasksPage />);
    const field = () => find('input', 'Search tasks');
    await type(field(), 'anna');
    expect([groups(), all('input', 'Add a task').length]).toEqual([[['No date', 'Task 1']], 0]);
    await type(field(), 'budget');
    expect(groups()).toEqual([['No date', 'Task 2']]);
    await type(field(), 'xyz ');
    expect(shown()).toContain('Nothing found for “xyz”');
    await press('Show all tasks');
    expect(groups()).toEqual([['No date', 'Task 1', 'Task 2', 'Task 3']]);
  });

  test('says where tasks come from while it is empty, and that the search for them is off', async () => {
    await show(<TasksPage />);
    expect(shown()).toContain('No open tasksAfter a summary Tandem finds what was agreed in the meeting.');
    expect(shown()).not.toContain('This is off');
    find('input', 'Add a task');
    await leave();
    findsTasks = false;
    await show(<TasksPage />);
    expect(shown()).toContain('This is off in Settings > Summary.');
    await press('Open the settings');
    expect(openSettings.mock.calls).toEqual([['summary']]);
    // They open over the page
    section = 'summary';
    await goTo('others');
    findsTasks = true;
    section = null;
    await goTo('mine');
    expect(shown()).not.toContain('This is off');
    await goTo('done');
    expect(shown()).toContain('Nothing done yet');
  });

  test('does not say that nothing was found if the others have something to do', async () => {
    tasks = [task('1', { owner: anna }), task('2', { owner: null }), task('3', { state: 'done' })];
    await show(<TasksPage />);
    expect(shown()).toContain('None of the open tasks is yours');
    expect(shown()).toContain('“You”');
    expect(shown()).not.toContain('No open tasks');
    await press('Show the others');
    expect(groups()).toEqual([['Anna', 'Task 1'], ['Nobody yet', 'Task 2']]);
    // What is done does not count
    await goTo('mine');
    tasks = [task('1', { owner: anna, state: 'done' })];
    await act(async () => tell('tasks-changed', { meeting_id: null }));
    expect(shown()).toContain('No open tasksAfter a summary');
  });

  test('can be loaded again after an error', async () => {
    tasks = [task('1')];
    const { get_tasks: works } = answers;
    answers.get_tasks = () => { throw 'The tasks could not be loaded.'; };
    await show(<TasksPage />);
    expect(shown()).toContain('The tasks could not be loaded.');
    answers.get_tasks = works;
    await press('Try again');
    expect(groups()).toEqual([['No date', 'Task 1']]);
  });

  test('follows what changes elsewhere', async () => {
    tasks = [task('1')];
    await show(<TasksPage />);
    tasks = [task('2')];
    await act(async () => tell('tasks-changed', { meeting_id: 'm' }));
    expect(groups()).toEqual([['No date', 'Task 2']]);
  });

  test.each<[string, () => void]>([
    ['when the app comes in front', () => { window.dispatchEvent(new Event('focus')); }],
    ['when the window is seen again', () => { inFront.dispatchEvent(new Event('visibilitychange')); }],
    ['when the tasks change', () => tell('tasks-changed', { meeting_id: null })],
  ])('knows that it is another day: %s', async (_when, happens) => {
    tasks = [task('1', { due_on: '2026-12-31' })];
    await show(<TasksPage />);
    expect([groups(), day('1')]).toEqual([[['Next 7 days', 'Task 1']], 'Tomorrow']);
    jest.setSystemTime(new Date(2027, 0, 2, 0, 30));
    await act(async () => happens());
    expect([groups(), day('1')]).toEqual([[['Overdue', 'Task 1']], 'Overdue: Thu, Dec 31']);
    await press('Today Sat, Jan 2', row('1').findByProps({ 'data-window': 'Day' }));
    expect(calls('change_task')).toEqual([{ id: '1', dueOn: '2027-01-02' }]);
  });

  test('knows that it is another day by itself, in a window that stays in front', async () => {
    jest.useFakeTimers({ now: new Date(2026, 11, 30, 23, 59, 30) });
    tasks = [task('1', { due_on: '2026-12-31' })];
    await show(<TasksPage />);
    await act(async () => { jest.advanceTimersByTime(20_000); });
    expect(day('1')).toBe('Tomorrow');
    await act(async () => { jest.advanceTimersByTime(60_000); });
    expect([groups(), day('1')]).toEqual([[['Today', 'Task 1']], 'Today']);
  });

  test('what was ticked off goes with the day', async () => {
    tasks = [task('1'), task('2')];
    await show(<TasksPage />);
    await tick('1');
    expect(groups()).toEqual([['No date', 'Task 1', 'Task 2']]);
    jest.setSystemTime(new Date(2026, 11, 31, 9));
    await act(async () => { window.dispatchEvent(new Event('focus')); });
    expect(groups()).toEqual([['No date', 'Task 2']]);
  });

  test('comes back from a meeting to the same tab, search and task, once', async () => {
    tasks = [task('1', { owner: anna }), task('2', { owner: anna, line_id: null })];
    await show(<TasksPage />);
    await goTo('others');
    await type(find('input', 'Search tasks'), 'task');
    const links = () => view!.root.findAllByType('a').filter(({ props }) => props.href.startsWith('/meeting-details'));
    // The text that was said, at its line. Without one only the meeting
    expect(links().map(({ props }) => [props.href, props.title])).toEqual([['/meeting-details?id=m&line=line-1', 'I will do it'], ['/meeting-details?id=m&from=tasks', 'I will do it']]);
    expect(links().map(textOf)).toEqual(['Weekly · 05:12', 'Weekly']);
    await act(async () => links()[1].props.onClick());
    await leave();
    await show(<TasksPage />);
    expect([groups(), find('input', 'Search tasks').props.value, scrolledTo]).toEqual([[['Anna', 'Task 1', 'Task 2']], 'task', ['2']]);
    await leave();
    await show(<TasksPage />);
    expect([find('input', 'Search tasks').props.value, scrolledTo]).toEqual(['', ['2']]);
  });
});

describe('a new task', () => {
  const add = () => act(async () => { view!.root.findAllByType('form')[0].props.onSubmit({ preventDefault() {} }); });
  const field = () => find('input', 'Add a task');

  test('is added with Enter, and the field is ready for the next one', async () => {
    await show(<TasksPage />);
    await type(field(), '  ');
    await add();
    await type(field(), 'Call the bank');
    await add();
    expect(calls('add_task')).toEqual([{ text: 'Call the bank', meetingId: null, owner: { kind: 'user' }, dueOn: null }]);
    expect([field().props.value, groups()]).toEqual(['', [['No date', 'Call the bank']]]);
  });

  test('comes back into the field if it could not be added, unless there is the next one already', async () => {
    let refuse!: (reason: string) => void;
    answers.add_task = () => new Promise((_, reject) => { refuse = reject; });
    await show(<TasksPage />);
    await type(field(), 'Call');
    await add();
    expect(field().props.value).toBe('');
    await act(async () => refuse('The task could not be added.'));
    expect([field().props.value, say.error.mock.calls]).toEqual(['Call', [['The task could not be added', {}]]]);
    await add();
    await type(field(), 'Write');
    await act(async () => refuse('The task could not be added.'));
    expect(field().props.value).toBe('Write');
  });
});

describe('a row', () => {
  /** In the window for the day, or for the owner */
  const windowOf = (id: string, name: string) => row(id).findByProps({ 'data-window': name });
  const field = () => view!.root.findByType('textarea');
  const key = (name: string) => act(async () => {
    const { onKeyDown, onBlur } = field().props;
    onKeyDown({ key: name, preventDefault() {}, nativeEvent: { isComposing: false }, currentTarget: { blur: () => void onBlur() } });
  });

  test('the text is changed in its place: Enter saves, and Escape does not', async () => {
    tasks = [task('1')];
    await show(<TasksPage />);
    await press('Change the text');
    expect(field().props.value).toBe('Task 1');
    await type(field(), 'Send the\n  draft');
    await key('Escape');
    expect([calls('change_task'), view!.root.findAllByType('textarea').length]).toEqual([[], 0]);
    await press('Change the text');
    await type(field(), 'Send the\n  draft');
    await key('Enter');
    expect(calls('change_task')).toEqual([{ id: '1', text: 'Send the draft' }]);
    expect([groups(), view!.root.findAllByType('textarea').length]).toEqual([[['No date', 'Send the draft']], 0]);
  });

  test('a text that could not be saved stays in the field', async () => {
    tasks = [task('1')];
    answers.change_task = () => { throw 'This task is not there any more.'; };
    await show(<TasksPage />);
    await press('Change the text');
    await type(field(), 'Other');
    await key('Enter');
    expect([field().props.value, say.error.mock.calls]).toEqual(['Other', [['This task is not there any more', {}]]]);
  });

  test('the day is chosen in a window, and without one the words are shown', async () => {
    tasks = [task('1', { due_words: 'by Friday' }), task('2')];
    await show(<TasksPage />);
    expect([day('1'), all('button', 'Said: “by Friday”').length, all('button', 'Add a day', row('2')).length]).toEqual(['by Friday', 1, 1]);
    const choices = () => windowOf('1', 'Day').findAllByType('button').filter(({ props }) => props.type === 'button').map(textOf);
    expect(choices()).toEqual(['Today Wed, Dec 30', 'Tomorrow Thu, Dec 31', 'Next Monday Mon, Jan 4', 'No date']);
    await press('Next Monday Mon, Jan 4', windowOf('1', 'Day'));
    expect([groups(), day('1')]).toEqual([[['Next 7 days', 'Task 1'], ['No date', 'Task 2']], 'Mon, Jan 4']);
    // The same once more changes nothing
    await press('Next Monday Mon, Jan 4', windowOf('1', 'Day'));
    const submit = (value: string) => act(async () => {
      windowOf('1', 'Day').findByType('form').props.onSubmit({ preventDefault() {}, currentTarget: { elements: { namedItem: () => ({ value }) } } });
    });
    await submit('2027-02-01');
    await press('No date', windowOf('1', 'Day'));
    expect(calls('change_task')).toEqual(['2027-01-04', '2027-02-01', null].map((dueOn) => ({ id: '1', dueOn })));
    expect(groups()).toEqual([['No date', 'Task 1', 'Task 2']]);
  });

  test('“No date” also takes away what was said about it', async () => {
    tasks = [task('1', { due_words: 'soon' })];
    await show(<TasksPage />);
    await press('No date', windowOf('1', 'Day'));
    expect([calls('change_task'), all('button', 'Add a day').length]).toEqual([[{ id: '1', dueOn: null }], 1]);
  });

  test('is given to a speaker of its meeting, to another person or to a typed name', async () => {
    tasks = [task('1')];
    await show(<TasksPage />);
    const give = () => windowOf('1', 'Give the task to');
    const offered = () => give().findAll(({ type, props }) => type === 'div' && 'data-group' in props).map((group) => [group.props['data-group'], ...group.findAllByType('button').map(textOf)]);
    // “You” is “Mine” in the menu, and nobody is offered twice
    expect(offered()).toEqual([['In this meeting', 'Speaker 2', 'Anna'], ['People', 'Boris2 meetings']]);
    await type(find('input', 'Give the task to'), 'bor');
    expect(offered()).toEqual([['People', 'Boris2 meetings'], [undefined, ' Give to “bor”']]);
    await type(find('input', 'Give the task to'), ' boris');
    expect(offered()).toEqual([['People', 'Boris2 meetings']]);
    await press('Boris2 meetings', give());
    tasks = [task('1')];
    await act(async () => tell('tasks-changed', { meeting_id: null }));
    await press('Speaker 2', give());
    tasks = [task('1')];
    await act(async () => tell('tasks-changed', { meeting_id: null }));
    await type(find('input', 'Give the task to'), ' Karl ');
    await press('Give to “Karl”', give());
    expect(calls('change_task').map(({ owner }) => owner)).toEqual([{ kind: 'person', id: 'boris' }, { kind: 'name', name: 'Speaker 2' }, { kind: 'name', name: 'Karl' }]);
    // It belongs to the others now
    expect(groups()).toEqual([]);
    await goTo('others');
    await press('Mine');
    expect(calls('change_task').at(-1)).toEqual({ id: '1', owner: { kind: 'user' } });
  });

  test('the window for the name opens when the menu has closed, and not without “Give to...”', async () => {
    tasks = [task('1')];
    await show(<TasksPage />);
    const menu = () => row('1').findByProps({ 'data-menu': true });
    const isOpen = () => row('1').findAll(({ type, props }) => type === 'section' && props['data-open']).length > 0;
    const close = async () => {
      const preventDefault = mock(() => {});
      await act(async () => menu().props.onBlur({ preventDefault }));
      return preventDefault.mock.calls.length;
    };
    expect([await close(), isOpen()]).toEqual([0, false]);
    await press('Give to...');
    expect(isOpen()).toBe(false);
    expect([await close(), isOpen()]).toEqual([1, true]);
  });

  test('a removed task can be brought back as it was', async () => {
    tasks = [task('1', { state: 'done', done_at: NOW.toISOString() }), task('2')];
    await show(<TasksPage />);
    await goTo('done');
    await press('Remove');
    expect([groups(), say.info.mock.calls.map(([text]) => text)]).toEqual([[], ['Task removed']]);
    const { action } = say.info.mock.calls[0][1];
    expect(action.label).toBe('Undo');
    await act(async () => action.onClick());
    expect(calls('set_task_state')).toEqual([{ id: '1', state: 'removed' }, { id: '1', state: 'done' }]);
    expect(groups()).toEqual([['Today', 'Task 1']]);
  });

  test('what could not be removed stays, and nothing offers to bring it back', async () => {
    tasks = [task('1')];
    answers.set_task_state = () => { throw 'The task could not be changed.'; };
    await show(<TasksPage />);
    await press('Remove');
    expect([groups(), say.info.mock.calls.length, say.error.mock.calls.length]).toEqual([[['No date', 'Task 1']], 0, 1]);
  });

  test('goes into Reminders once, and only on a Mac', async () => {
    tasks = [task('1')];
    await show(<TasksPage />);
    await press('Add to Reminders');
    expect(calls('add_task_to_reminders')).toEqual([{ id: '1' }]);
    expect(find('button', 'In Reminders').props.disabled).toBe(true);
    await leave();
    platform = 'windows';
    tasks = [task('1')];
    await show(<TasksPage />);
    expect(shown()).not.toContain('Reminders');
  });
});

describe('the tasks of a meeting', () => {
  const onShowLine = mock((_id: string) => {});
  let canFind: boolean;
  let model: string | null;
  function Panel({ isOpen = true }) {
    const props = { ...useMeetingTasks('m'), meetingId: 'm', canFind, model };
    return <><header><TasksToolbar {...props} /></header><TasksPanel {...props} isOpen={isOpen} onShowLine={onShowLine} /></>;
  }
  const inToolbar = () => textOf(view!.root.findByType('header')).trim();
  beforeEach(() => {
    [canFind, model] = [true, 'gemma3:4b'];
    onShowLine.mockClear();
  });
  const become = (next: Partial<TaskSearch>, meeting_id: string | null = 'm') => act(async () => {
    search = { state: 'done', error: null, ended_at: '', ...next };
    tell('tasks-changed', { meeting_id });
  });

  test('are first those of the user, then those of the others with their names, then what is done', async () => {
    tasks = [task('1', { owner: anna }), task('2', { state: 'done' }), task('3', { for_whom: anna }), task('4', { owner: null, said_at: null }), task('5', { line_id: null })];
    await show(<Panel />);
    expect(groups()).toEqual([['Yours', 'Task 3', 'Task 5'], ['Others', 'Task 1', 'Task 4'], ['Done', 'Task 2']]);
    const about = (id: string) => row(id).findAllByType('p').map(textOf);
    expect(['3', '5', '1', '4', '2'].map(about)).toEqual([['for Anna · 05:12'], [], ['Anna · 05:12'], ['Nobody yet · Show in the transcript'], ['You · 05:12']]);
    await press('05:12', row('1'));
    expect(onShowLine.mock.calls).toEqual([['line-1']]);
    // What is ticked off stays until the panel is closed
    await tick('1');
    expect(groups()[1]).toEqual(['Others', 'Task 1', 'Task 4']);
    await act(async () => view!.update(<TasksProvider><Panel isOpen={false} /></TasksProvider>));
    expect(groups().slice(1)).toEqual([['Others', 'Task 4'], ['Done', 'Task 1', 'Task 2']]);
  });

  test('can be looked for, and it says who gets the transcript', async () => {
    search = { state: 'never', error: null, ended_at: null };
    await show(<Panel />);
    expect(shown()).toContain('Find out who has agreed to do what, and until when. The transcript and your notes go to gemma3:4b for this.');
    await press('Find tasks');
    expect(calls('find_tasks')).toEqual([{ meetingId: 'm' }]);
    await become({ state: 'running' });
    expect([shown().includes('Looking for tasks...'), inToolbar()]).toEqual([true, '']);
    await press('Stop');
    expect(calls('stop_finding_tasks')).toEqual([{ meetingId: 'm' }]);
    await become({ state: 'done' });
    expect([shown().includes('No tasks were found in this meeting.'), inToolbar()]).toEqual([true, 'Look again']);
    expect(find('button', 'Look again').props.title).toStartWith('The transcript and your notes go to gemma3:4b.');
    await press('Look again');
    expect(calls('find_tasks')).toHaveLength(2);
    // About another meeting
    await become({ state: 'running' }, 'other');
    expect(shown()).not.toContain('Looking for tasks...');
    await become({ state: 'running' }, null);
    expect(shown()).toContain('Looking for tasks...');
  });

  test('tell why they were not found, and keep the others', async () => {
    tasks = [task('1')];
    search = { state: 'failed', error: 'Ollama did not answer.', ended_at: '' };
    await show(<Panel />);
    expect([textOf(view!.root.findByProps({ role: 'alert' })), groups(), inToolbar()]).toEqual(['Ollama did not answer.Try again', [['Yours', 'Task 1']], '']);
    answers.find_tasks = () => { throw 'There is no key for OpenAI.'; };
    await press('Try again');
    expect(say.error.mock.calls).toEqual([['There is no key for OpenAI', {}]]);
  });

  test('that the user has written do not hide that nobody has looked', async () => {
    search = { state: 'never', error: null, ended_at: null };
    tasks = [task('1')];
    await show(<Panel />);
    expect([inToolbar(), shown().includes('Find out who')]).toEqual(['Find tasks', false]);
  });

  test('need a model, and something to read', async () => {
    search = { state: 'never', error: null, ended_at: null };
    model = null;
    await show(<Panel />);
    expect(find('button', 'Find tasks').props.disabled).toBe(true);
    expect(shown()).toContain('Choose a model in Settings > Summary first.');
    await leave();
    canFind = false;
    await show(<Panel />);
    expect([shown().includes('This meeting has no transcript and no notes'), all('button', 'Find tasks').length]).toEqual([true, 0]);
  });

  test('a new one belongs to the meeting and to the user', async () => {
    await show(<Panel />);
    await type(find('input', 'Add a task'), 'Call');
    await act(async () => { view!.root.findByType('form').props.onSubmit({ preventDefault() {} }); });
    expect(calls('add_task')).toEqual([{ text: 'Call', meetingId: 'm', owner: { kind: 'user' }, dueOn: null }]);
  });
});

describe('the tasks in a summary', () => {
  const onShowAll = mock(() => {});
  function InSummary({ isOpen = true, ...props }: { isOpen?: boolean; canFind?: boolean; model?: string | null }) {
    return <SummaryTasks {...useMeetingTasks('m')} meetingId="m" isOpen={isOpen} canFind model="gemma3:4b" onShowAll={onShowAll} {...props} />;
  }
  const draw = (props = {}) => act(async () => view!.update(<TasksProvider><InSummary {...props} /></TasksProvider>));
  const names = () => view!.root.findAllByType('li').map((one) => one.findByProps({ type: 'checkbox' }).props['aria-label']);

  test('are five open ones, first those of the user, each in one line', async () => {
    tasks = [
      task('1', { owner: anna, due_on: '2026-12-30' }), task('2', { due_on: '2027-01-08' }), task('3', { due_on: '2026-12-31' }), task('4', { state: 'done' }),
      task('5', { owner: null, due_words: 'next week' }), task('6', { owner: anna, due_on: '2027-01-04' }), task('7', { owner: anna }),
    ];
    await show(<InSummary />);
    expect(names()).toEqual(['Task 3', 'Task 2', 'Task 1', 'Task 6', 'Task 5']);
    expect(view!.root.findAllByType('li').map((one) => textOf(one).split('Today')[0])).toEqual(['Task 3Tomorrow', 'Task 2Jan 8', 'Task 1Anna ·', 'Task 6Anna ·Mon', 'Task 5Nobody yet ·next week']);
    expect(all('button', 'More actions for Task 3')).toEqual([]);
    expect(textOf(find('button', 'Show all tasks of the meeting'))).toBe('All 6 ');
    await press('Show all tasks of the meeting');
    expect(onShowAll).toHaveBeenCalledTimes(1);
  });

  test('one that is ticked off stays in its place until the summary is closed', async () => {
    tasks = Array.from({ length: 6 }, (_, index) => task(String(index), { due_on: `2027-01-0${index + 1}` }));
    await show(<InSummary />);
    await tick('short-1');
    expect([names(), textOf(find('button', 'Show all tasks of the meeting')), tasks[1].state]).toEqual([['Task 0', 'Task 1', 'Task 2', 'Task 3', 'Task 4'], 'All 5 ', 'done']);
    expect(all('button', 'Task 1')[0].props.className).toContain('line-through');
    await draw({ isOpen: false });
    await draw();
    expect(names()).toEqual(['Task 0', 'Task 2', 'Task 3', 'Task 4', 'Task 5']);
  });

  test('say while they are looked for, and why that has failed', async () => {
    search = { state: 'running', error: null, ended_at: null };
    await show(<InSummary />);
    expect(shown()).toBe(' Looking for tasks...');
    search = { state: 'failed', error: 'Ollama did not answer.', ended_at: '' };
    // Those from before stay
    tasks = [task('1')];
    await act(async () => tell('tasks-changed', { meeting_id: 'm' }));
    expect([names(), shown().includes('Could not look for tasks. Ollama did not answer.')]).toEqual([['Task 1'], true]);
    await press('Try again');
    expect(calls('find_tasks')).toEqual([{ meetingId: 'm' }]);
  });

  test('can be looked for if nobody has done that, and are nothing if there are none', async () => {
    search = { state: 'never', error: null, ended_at: null };
    await show(<InSummary />);
    await act(async () => { view!.root.findByType('button').props.onClick(); });
    expect([view!.root.findByType('button').props.title, calls('find_tasks').length]).toEqual(['The transcript and your notes go to gemma3:4b', 1]);
    for (const without of [{ canFind: false }, { model: null }]) {
      await draw(without);
      expect(view!.toJSON()).toBeNull();
    }
    await leave();
    // The text of the summary has them then
    findsTasks = false;
    await show(<InSummary />);
    expect(view!.toJSON()).toBeNull();
    await leave();
    [findsTasks, search] = [true, { state: 'done', error: null, ended_at: '' }];
    tasks = [task('1', { state: 'done' })];
    await show(<InSummary />);
    expect(view!.toJSON()).toBeNull();
  });
});

describe('the focus of the keyboard', () => {
  const focused: string[] = [];
  /** A row with three parts, as far as the page knows it */
  const fakeRow = (id: string) => {
    const fake: any = { id };
    fake.parts = ['check', 'day', 'menu'].map((name) => ({ isConnected: true, closest: () => fake, focus: () => { focused.push(`${id} ${name}`); } }));
    fake.querySelectorAll = () => fake.parts;
    return fake;
  };
  let rows: any[];
  const field = { focus: () => { focused.push('field'); } };
  const draw = () => view!.update(<KeepsFocus><i /></KeepsFocus>);
  const area = () => view!.root.findByType('div').props;
  /** The page is drawn with other rows, and the element that had the focus is gone */
  const become = (next: any[], gone: any) => act(async () => {
    gone.isConnected = false;
    rows = next;
    draw();
  });
  const [a, b, c] = ['a', 'b', 'c'];
  beforeEach(async () => {
    focused.length = 0;
    (document as any).body = (document as any).activeElement = {};
    rows = [a, b, c].map(fakeRow);
    await act(async () => { view = create(<KeepsFocus><i /></KeepsFocus>, { createNodeMock: () => ({ querySelectorAll: () => rows, querySelector: () => field }) }); });
  });

  test('goes with a task into another group, and to the next one if the task is gone', async () => {
    const day = rows[0].parts[1];
    area().onFocus({ target: day });
    // Its window, which is elsewhere in the page, is not the last part of a row
    area().onFocus({ target: { closest: () => null } });
    await become([b, c, a].map(fakeRow), day);
    expect(focused).toEqual(['a day']);
    const menu = rows[2].parts[2];
    area().onFocus({ target: menu });
    await become([b, c].map(fakeRow), menu);
    expect(focused).toEqual(['a day', 'c menu']);
    area().onFocus({ target: rows[0].parts[0] });
    await become([], rows[0].parts[0]);
    expect(focused.at(-1)).toBe('field');
  });

  test('is not taken from elsewhere', async () => {
    // The row is still there
    area().onFocus({ target: rows[0].parts[0] });
    await act(async () => draw());
    // The user has clicked beside the tasks
    area().onBlur({ target: rows[0].parts[0], relatedTarget: null });
    await become([b].map(fakeRow), rows[0].parts[0]);
    // Something else has it
    area().onFocus({ target: rows[0].parts[0] });
    (document as any).activeElement = {};
    await become([c].map(fakeRow), rows[0].parts[0]);
    expect(focused).toEqual([]);
  });
});

test('Home shows three tasks that are due, and besides those that were ticked off there, until the next day', async () => {
  tasks = [task('1'), task('2', { due_on: '2027-01-01' })];
  await show(<DueTasks />);
  expect(view!.toJSON()).toBeNull();
  await leave();
  tasks = [...['a', 'b', 'c', 'd'].map((id) => task(id, { due_on: '2026-12-30' })), task('e', { due_on: '2026-12-01' })];
  await show(<DueTasks />);
  const rows = () => view!.root.findAllByType('li').map(({ props }) => props.id);
  expect([rows(), find('a', 'All tasks').props.href]).toEqual([['e', 'a', 'b'], '/tasks']);
  await tick('e');
  expect([rows(), tasks.at(-1)!.state]).toEqual([['e', 'a', 'b', 'c'], 'done']);
  await tick('b');
  expect(rows()).toEqual(['e', 'a', 'b', 'c', 'd']);
  // A wrong click. The row stays where it is
  await tick('b');
  expect([rows(), tasks[1].state]).toEqual([['e', 'a', 'b', 'c', 'd'], 'open']);
  await leave();
  await show(<DueTasks />);
  expect(rows()).toEqual(['a', 'b', 'c']);
  for (const id of ['a', 'b', 'c']) await tick(id);
  expect(rows()).toEqual(['a', 'b', 'c', 'd']);
  // The window was open all night
  tasks = [task('f', { due_on: '2026-12-31' }), ...tasks];
  jest.setSystemTime(new Date(2026, 11, 31, 9));
  await act(async () => tell('tasks-changed', { meeting_id: null }));
  expect(rows()).toEqual(['d', 'f']);
});

test('the page of a person shows what they have promised, and what others have promised to them', async () => {
  tasks = [
    task('1', { owner: anna, due_on: '2027-01-08' }), task('2', { owner: anna, due_on: '2026-12-29', for_whom: you }), task('3', { for_whom: anna }),
    task('4', { owner: anna, state: 'done' }), task('5'), task('6', { owner: anna, for_whom: anna }),
  ];
  await show(<PersonTasks person={people[0]} />);
  expect(groups()).toEqual([['Tasks', 'Task 2', 'Task 1', 'Task 6'], ['For Anna', 'Task 3']]);
  // Who does it, and for whom only if that is somebody else
  expect([textOf(row('2')), textOf(row('3'))].map((text) => /for you|You|for Anna/.exec(text)?.[0])).toEqual(['for you', 'You']);
  await act(async () => view!.update(<TasksProvider><PersonTasks person={people[1]} /></TasksProvider>));
  expect(groups()).toEqual([]);
});

test('the page of a person shows five of many tasks, and all only if the user wants them', async () => {
  tasks = Array.from({ length: 7 }, (_, index) => task(String(index), { owner: anna }));
  await show(<PersonTasks person={people[0]} />);
  expect(groups()[0]).toHaveLength(1 + 5);
  await press('Show all 7');
  expect(groups()[0]).toHaveLength(1 + 7);
});

test('the search for tasks is switched off in the settings, and a switch that was not saved goes back', async () => {
  await show(<FindTasksRow />);
  const control = () => view!.root.findAll(({ props }) => props.id === 'find-tasks' && props.onCheckedChange)[0].props;
  expect(control().checked).toBe(true);
  await act(async () => control().onCheckedChange(false));
  expect([calls('set_task_settings'), control().checked]).toEqual([[{ settings: { finds_tasks: false } }], false]);
  answers.set_task_settings = () => { throw 'The settings for tasks could not be saved.'; };
  await act(async () => control().onCheckedChange(true));
  expect([control().checked, say.error.mock.calls.length]).toEqual([false, 1]);
  await leave();
  answers.get_task_settings = () => { throw 'The settings for tasks could not be read.'; };
  await show(<FindTasksRow />);
  expect(shown()).toContain('The settings for tasks could not be read.');
});
