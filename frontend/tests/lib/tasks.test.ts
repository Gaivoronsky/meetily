import { describe, expect, test } from 'bun:test';
import {
  byDay, byDoneDay, byOwner, dayAfter, dayInShort, dayInWords, dayOf, dueOfUser, findTasks, isOverdue, nextMonday, type Task, userFirst, withOpenTasks, withTask,
} from '../../src/lib/tasks';

/** A Wednesday */
const TODAY = '2026-12-30';
const anna = { name: 'Anna', is_user: false, person_id: 'anna' };
const you = { name: 'You', is_user: true, person_id: null };
const named = (name: string) => ({ name, is_user: false, person_id: null });
const task = (id: string, more: Partial<Task> = {}): Task => ({
  id, text: `Task ${id}`, owner: you, for_whom: null, due_on: null, due_words: null, state: 'open', done_at: null, created_at: '2026-12-29T10:00:00Z',
  is_in_reminders: false, meeting: { id: 'm', title: 'Weekly', started: '2026-12-29T18:05:00+03:00' }, said_at: 312, line_id: 'l1', quote: 'I will send it', ...more,
});
const ids = (groups: Array<{ title: string; tasks: Task[] }>) => groups.map(({ title, tasks }) => [title, ...tasks.map(({ id }) => id)]);

test('a day is that of the computer, also late in the evening', () => {
  expect([new Date(2027, 0, 8, 0, 5), new Date(2027, 0, 8, 23, 55)].map(dayOf)).toEqual(['2027-01-08', '2027-01-08']);
  expect([dayAfter(TODAY, 1), dayAfter(TODAY, 2), dayAfter('2028-02-28', 1), dayAfter('2027-03-01', -1)]).toEqual(['2026-12-31', '2027-01-01', '2028-02-29', '2027-02-28']);
});

test('next Monday is never today', () => {
  expect(['2027-01-03', '2027-01-04', '2027-01-05', '2027-01-10'].map(nextMonday)).toEqual(['2027-01-04', '2027-01-11', '2027-01-11', '2027-01-11']);
});

test('a day in words has its weekday, and a year only if it is far away', () => {
  const words = ['2026-12-30', '2026-12-31', '2027-01-08', '2026-12-29', '2027-12-30', '2025-12-30'].map((day) => dayInWords(day, TODAY));
  expect(words).toEqual(['Today', 'Tomorrow', 'Fri, Jan 8', 'Tue, Dec 29', 'Thu, Dec 30, 2027', 'Tue, Dec 30, 2025']);
});

test('where there is little room a day of the next week is only its name', () => {
  expect(['2026-12-29', TODAY, '2026-12-31', '2027-01-01', '2027-01-05', '2027-01-06'].map((day) => dayInShort(day, TODAY)))
    .toEqual(['Dec 29', 'Today', 'Tomorrow', 'Fri', 'Tue', 'Jan 6']);
});

test('tasks are put into groups by their day, also over the end of a month and of a year', () => {
  const on = (day: string | null) => task(day ?? 'none', { due_on: day });
  const all = [null, '2027-02-01', '2027-01-07', '2027-01-06', '2026-12-31', TODAY, '2026-12-29', '2026-11-30'].map(on);
  expect(ids(byDay(all, TODAY))).toEqual([
    ['Overdue', '2026-11-30', '2026-12-29'], ['Today', TODAY], ['Next 7 days', '2026-12-31', '2027-01-06'], ['Later', '2027-01-07', '2027-02-01'], ['No date', 'none'],
  ]);
  expect(ids(byDay([on(null)], TODAY))).toEqual([['No date', 'none']]);
  // Tasks of the same day stay in the order of the meetings
  expect(ids(byDay([task('b', { due_on: TODAY }), task('a', { due_on: TODAY })], TODAY))).toEqual([['Today', 'b', 'a']]);
});

test('tasks of others are put into groups by name, and what nobody has taken comes last', () => {
  const groups = byOwner([
    task('1', { owner: null }), task('2', { owner: named('boris') }), task('3', { owner: anna }), task('4', { owner: named('Boris') }), task('5', { owner: anna, due_on: TODAY }),
  ]);
  expect(ids(groups)).toEqual([['Anna', '5', '3'], ['boris', '2', '4'], ['Nobody yet', '1']]);
  expect(groups.map(({ personId }) => personId)).toEqual(['anna', null, null]);
});

test('somebody who was only named is with the person of this name, if there is only one', () => {
  const groups = byOwner([task('1', { owner: named('anna') }), task('2', { owner: anna }), task('3', { owner: named('Anna B') })]);
  expect(ids(groups)).toEqual([['Anna', '1', '2'], ['Anna B', '3']]);
  expect(groups.map(({ personId }) => personId)).toEqual(['anna', null]);
  // Nobody knows which one
  expect(ids(byOwner([task('1', { owner: named('Anna') }), task('2', { owner: anna }), task('3', { owner: { ...anna, person_id: 'other' } }), task('4', { owner: anna })])))
    .toEqual([['Anna', '1'], ['Anna', '2', '4'], ['Anna', '3']]);
  // Also if a search has found only one of them
  const all = [task('1', { owner: named('Anna') }), task('2', { owner: anna }), task('3', { owner: { ...anna, person_id: 'other' } })];
  expect(ids(byOwner(all.slice(0, 2), all))).toEqual([['Anna', '1'], ['Anna', '2']]);
});

test('people with the same name stay apart, and so does Speaker 2 of two meetings', () => {
  const inMeeting = (id: string) => ({ id, title: id, started: '' });
  expect(ids(byOwner([
    task('1', { owner: anna }), task('2', { owner: { ...anna, person_id: 'other' } }),
    task('3', { owner: named('Speaker 2'), meeting: inMeeting('m1') }), task('4', { owner: named('Speaker 2'), meeting: inMeeting('m2') }), task('5', { owner: named('Speaker 2'), meeting: inMeeting('m1') }),
  ]))).toEqual([['Anna', '1'], ['Anna', '2'], ['Speaker 2', '3', '5'], ['Speaker 2', '4']]);
});

test('what is done is put into groups by the day on which it was done, the newest first', () => {
  const at = (id: string, day: number) => task(id, { state: 'done', done_at: new Date(2026, 11, day, 9).toISOString() });
  expect(ids(byDoneDay([at('a', 21), at('b', 30), at('c', 29), at('d', 30)], new Date(2026, 11, 30, 12)))).toEqual([['Today', 'b', 'd'], ['Yesterday', 'c'], ['Dec 21', 'a']]);
});

test('due is what the user has to do today, or should have done', () => {
  const all = [
    task('today', { due_on: TODAY }), task('late', { due_on: '2026-12-01' }), task('tomorrow', { due_on: '2026-12-31' }), task('none'),
    task('done', { due_on: TODAY, state: 'done' }), task('of-anna', { due_on: TODAY, owner: anna }), task('of-nobody', { due_on: TODAY, owner: null }),
  ];
  expect(dueOfUser(all, TODAY).map(({ id }) => id)).toEqual(['late', 'today']);
  expect(all.filter((one) => isOverdue(one, TODAY)).map(({ id }) => id)).toEqual(['late']);
  expect(isOverdue(task('done', { due_on: '2026-12-01', state: 'done' }), TODAY)).toBe(false);
});

test('the search wants all words, in the text, the names or the title of the meeting', () => {
  const all = [task('1', { text: 'Send the draft', for_whom: named('Boris') }), task('2', { text: 'Call the bank', owner: anna }), task('3', { text: 'Отправить отчёт', meeting: null })];
  const found = (text: string) => findTasks(all, text).map(({ id }) => id);
  expect(['', ' ', 'DRAFT', 'draft boris', 'boris weekly', 'anna', 'weekly', 'отчёт', 'draft anna'].map(found)).toEqual([
    ['1', '2', '3'], ['1', '2', '3'], ['1'], ['1'], ['1'], ['2'], ['1', '2'], ['3'], [],
  ]);
});

test('a changed task takes the place of the one from before, and a removed one goes', () => {
  const all = [task('1'), task('2')];
  expect(withTask(all, task('2', { text: 'Other' })).map(({ text }) => text)).toEqual(['Task 1', 'Other']);
  expect(withTask(all, task('1', { state: 'removed' })).map(({ id }) => id)).toEqual(['2']);
});

describe('the open tasks in a text that leaves the app', () => {
  const tasks = [
    task('1', { owner: anna, due_on: '2027-01-08', text: 'Send the contract' }), task('2', { text: 'Call the bank', due_words: 'next week' }), task('3', { state: 'done' }),
    task('4', { owner: null, text: 'Find a room' }), task('5', { text: 'Pay the invoice', due_on: '2027-01-04' }), task('6', { state: 'removed' }),
  ];
  const LIST = '- [ ] Pay the invoice (2027-01-04)\n- [ ] Call the bank (next week)\n- [ ] Anna: Send the contract (2027-01-08)\n- [ ] Find a room';

  test('those of the user come first and have no name, and all are in the order of their days', () => {
    expect(userFirst(tasks).map(({ id }) => id)).toEqual(['5', '2', '3', '6', '1', '4']);
    expect(withOpenTasks('All is well.', tasks)).toBe(`All is well.\n\n${LIST}`);
  });

  test('they are where the page has them: after the first paragraph, or before everything', () => {
    expect(withOpenTasks('It stays.\nAll agree.\n\n- One\n- Two\n', tasks)).toBe(`It stays.\nAll agree.\n\n${LIST}\n\n- One\n- Two`);
    expect(withOpenTasks('It stays.\n- One', tasks)).toBe(`It stays.\n\n${LIST}\n\n- One`);
    for (const summary of ['## Decisions\n\nIt stays.', '- One\n- Two', '**Decisions**\n\nIt stays.', '| a | b |\n| --- | --- |', '1. One']) {
      expect(withOpenTasks(summary, tasks)).toBe(`${LIST}\n\n${summary}`);
    }
    // Bold words at the beginning are a paragraph
    expect(withOpenTasks('**Anna** has won.\n\n- One', tasks)).toStartWith('**Anna** has won.\n\n- [ ]');
  });

  test('without open ones the text stays as it is', () => {
    expect(withOpenTasks('It stays.\n', tasks.filter(({ state }) => state !== 'open'))).toBe('It stays.\n');
  });

  test('what was not said in the meeting stays with the user: it is from the notes, or typed', () => {
    const own = [task('7', { text: 'Ask for more money', quote: null, said_at: null, line_id: null }), task('8', { text: 'Look for another supplier', owner: anna, quote: null })];
    expect(withOpenTasks('All is well.', [...own, ...tasks])).toBe(`All is well.\n\n${LIST}`);
    expect(withOpenTasks('All is well.\n', own)).toBe('All is well.\n');
    // An imported text can have no times, but it has lines
    expect(withOpenTasks('All is well.', [task('9', { said_at: null, line_id: null })])).toBe('All is well.\n\n- [ ] Task 9');
  });

  test('a letter to others has none', () => {
    for (const subject of ['**Subject:** Launch on 5 April', '**Тема:** Запуск 5 апреля', '**Objet :** Lancement', '**件名：**開始', '**Subject**: Launch']) {
      const letter = `${subject}\n\nHi everybody,\n\nit stays.\n\n- Anna sends the contract\n`;
      expect(withOpenTasks(letter, tasks)).toBe(letter);
    }
    // These have a title with a colon, or only begin with bold words
    for (const summary of ['**Decisions:**\n\nIt stays.', '**Anna** said: it stays.', 'It stays: **Subject:** is open.']) {
      expect(withOpenTasks(summary, tasks)).toContain('- [ ] Call the bank');
    }
  });
});
