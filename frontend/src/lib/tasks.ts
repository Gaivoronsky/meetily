import { invoke } from '@tauri-apps/api/core';
import { isPerson } from './people';
import { groupByDay } from './time';

// Tasks from meetings, matching src-tauri/src/database/repositories/task.rs and src-tauri/src/tasks/commands.rs

/** A person of a task, as they are called now */
export interface TaskPerson {
  name: string;
  is_user: boolean;
  person_id: string | null;
}

export type TaskState = 'open' | 'done' | 'removed';

export interface Task {
  id: string;
  text: string;
  owner: TaskPerson | null;
  for_whom: TaskPerson | null;
  /** "2027-01-08" */
  due_on: string | null;
  /** As it was said: "by Friday" */
  due_words: string | null;
  state: TaskState;
  done_at: string | null;
  created_at: string;
  /** It was put into Reminders */
  is_in_reminders: boolean;
  /** null: written by the user without a meeting. `started` is RFC 3339 in local time */
  meeting: { id: string; title: string; started: string } | null;
  /** Seconds from the beginning of the meeting, or null in imported texts without times */
  said_at: number | null;
  /** The line that is there now */
  line_id: string | null;
  /** The line as it was then */
  quote: string | null;
}

/** Whose task it is, as the user says. In a meeting a name can be that of a speaker, like "Speaker 2". null is nobody */
export type WhoseTask = { kind: 'user' } | { kind: 'person'; id: string } | { kind: 'name'; name: string } | null;

/** Whether somebody has looked for tasks in a meeting */
export interface TaskSearch {
  state: 'never' | 'running' | 'done' | 'failed';
  error: string | null;
  /** Of the last one that has ended */
  ended_at: string | null;
}

export interface NewTask {
  text: string;
  meetingId: string | null;
  owner: WhoseTask;
  dueOn: string | null;
}

/** Only what is given changes. null means nobody, or no day */
export interface TaskChange {
  text?: string;
  owner?: WhoseTask;
  forWhom?: WhoseTask;
  dueOn?: string | null;
}

export interface TaskSettings {
  /** After a summary its model reads the transcript once more */
  finds_tasks: boolean;
}

/** A text that is longer is refused */
export const MOST_LETTERS = 500;

/** Event: read the tasks again. Its `meeting_id` is null if it is about no meeting, or about several */
export const TASKS_CHANGED = 'tasks-changed';
export interface TasksChanged {
  meeting_id: string | null;
}

/** What changes a task gives it as it is then */
export const TasksAPI = {
  /** Of all meetings, the newest first, without those that are removed or were done more than 90 days ago */
  list: () => invoke<Task[]>('get_tasks'),
  ofMeeting: (meetingId: string) => invoke<{ tasks: Task[]; search: TaskSearch }>('get_meeting_tasks', { meetingId }),
  add: (task: NewTask) => invoke<Task>('add_task', { ...task }),
  change: (id: string, change: TaskChange) => invoke<Task>('change_task', { ...change, id }),
  /** Also back from `removed` */
  setState: (id: string, state: TaskState) => invoke<Task>('set_task_state', { id, state }),
  /** Begins a search. What it finds comes with the event */
  find: (meetingId: string) => invoke<void>('find_tasks', { meetingId }),
  stopFinding: (meetingId: string) => invoke<void>('stop_finding_tasks', { meetingId }),
  /** macOS only */
  addToReminders: (id: string) => invoke<Task>('add_task_to_reminders', { id }),
  settings: () => invoke<TaskSettings>('get_task_settings'),
  setSettings: (settings: TaskSettings) => invoke<void>('set_task_settings', { settings }),
};

// A day is "2027-01-08", as the user's calendar has it. So days can be compared as texts

export const dayOf = (date: Date) => [date.getFullYear(), date.getMonth() + 1, date.getDate()].map((part) => String(part).padStart(2, '0')).join('-');

function dateOf(day: string): Date {
  const [year, month, date] = day.split('-').map(Number);
  return new Date(year, month - 1, date);
}

export function dayAfter(day: string, days: number): string {
  const date = dateOf(day);
  date.setDate(date.getDate() + days);
  return dayOf(date);
}

export const nextMonday = (today: string) => dayAfter(today, (8 - dateOf(today).getDay()) % 7 || 7);

/** "Fri, Jan 8", or "Fri, Jan 8, 2027" */
export const weekdayAndDay = (day: string, hasYear = false) => (
  dateOf(day).toLocaleDateString('en-US', { weekday: 'short', month: 'short', day: 'numeric', year: hasYear ? 'numeric' : undefined })
);

/** "Today", "Tomorrow" or "Fri, Jan 8". Far from today also with the year */
export function dayInWords(day: string, today: string): string {
  if (day === today) return 'Today';
  if (day === dayAfter(today, 1)) return 'Tomorrow';
  return weekdayAndDay(day, day <= dayAfter(today, -300) || day >= dayAfter(today, 300));
}

/** "Wed" for the next days, otherwise "Jan 8". Where there is little room */
export function dayInShort(day: string, today: string): string {
  if (day === today || day === dayAfter(today, 1)) return dayInWords(day, today);
  const isNear = day > today && day < dayAfter(today, 7);
  return dateOf(day).toLocaleDateString('en-US', isNear ? { weekday: 'short' } : { month: 'short', day: 'numeric' });
}

export const isOverdue = ({ state, due_on }: Task, today: string) => state === 'open' && due_on !== null && due_on < today;

/** Of the same day in the order from before. Without a day at the end */
const soonestFirst = (tasks: Task[]) => [...tasks].sort((one, other) => (one.due_on ?? '9999').localeCompare(other.due_on ?? '9999'));

/** What the user has to do today, or should have done before */
export const dueOfUser = (tasks: Task[], today: string) => (
  soonestFirst(tasks.filter(({ state, owner, due_on }) => state === 'open' && owner?.is_user && due_on !== null && due_on <= today))
);

/** What the user has to do, and then what the others have to do */
export const userFirst = (tasks: Task[]) => {
  const isOfUser = ({ owner }: Task) => owner?.is_user ?? false;
  return [...soonestFirst(tasks.filter(isOfUser)), ...soonestFirst(tasks.filter((task) => !isOfUser(task)))];
};

/** What is no text of its own in Markdown. The page shows a line of bold text as a heading */
const NO_PARAGRAPH = /^\s*($|#{1,6}\s|[-*+]\s|\d+[.)]\s|[|>]|```|\*\*[^*]+\*\*\s*$)/;

/** "**Subject:** The launch" in any language: such a text is a letter that the user sends to others */
export const isLetter = (summary: string) => /^\s*\*\*[^*\n]+(?:[:：]\*\*|\*\*[:：])[ \t]*\S/.test(summary);

/**
 * A summary as it leaves the app: with the tasks that are still open after its first paragraph, where the page has them.
 * What has no name is for the user, or nobody has taken it yet. There is no title, because it would be in another language.
 *
 * Others can get this text. So it has only tasks that were said in the meeting: the rest is from the private notes, or the
 * user has typed it. A letter has none.
 */
export function withOpenTasks(summary: string, tasks: Task[]): string {
  if (isLetter(summary)) return summary;
  const said = tasks.filter(({ state, quote }) => state === 'open' && quote !== null);
  const open = userFirst(said).map(({ text, owner, due_on, due_words }) => {
    const until = due_on ?? due_words;
    return `- [ ] ${owner && !owner.is_user ? `${owner.name}: ` : ''}${text}${until ? ` (${until})` : ''}`;
  });
  if (open.length === 0) return summary;
  const lines = summary.trim().split('\n');
  const end = lines.findIndex((line) => NO_PARAGRAPH.test(line));
  const first = end < 0 ? lines : lines.slice(0, end);
  return [first, open, lines.slice(first.length)].map((part) => part.join('\n').trim()).filter(Boolean).join('\n\n');
}

export interface TaskGroup {
  key: string;
  title: string;
  tasks: Task[];
  /** Of the person who is the title */
  personId?: string | null;
}

/** When something has to be done. Only groups that have something */
export function byDay(tasks: Task[], today: string): TaskGroup[] {
  const inAWeek = dayAfter(today, 7);
  const titleOf = ({ due_on: day }: Task) => {
    if (day === null) return 'No date';
    if (day <= today) return day === today ? 'Today' : 'Overdue';
    return day <= inAWeek ? 'Next 7 days' : 'Later';
  };
  return ['Overdue', 'Today', 'Next 7 days', 'Later', 'No date']
    .map((title) => ({ key: title, title, tasks: soonestFirst(tasks.filter((task) => titleOf(task) === title)) }))
    .filter((group) => group.tasks.length > 0);
}

const NOBODY = 'Nobody yet';

/** The people among the owners by their names in small letters. null: more than one has this name */
function peopleByName(tasks: Task[]): Map<string, TaskPerson | null> {
  const people = new Map<string, TaskPerson | null>();
  for (const { owner } of tasks) {
    if (!owner?.person_id) continue;
    const name = owner.name.toLowerCase();
    people.set(name, people.has(name) && people.get(name)?.person_id !== owner.person_id ? null : owner);
  }
  return people;
}

/**
 * Who has to do something, in alphabetical order. What nobody has taken comes last. Somebody who was only named stands with
 * the person of this name, if there is only one.
 */
export function byOwner(tasks: Task[], all = tasks): TaskGroup[] {
  const people = peopleByName(all);
  const groups = new Map<string, TaskGroup>();
  for (const task of soonestFirst(tasks)) {
    const person = task.owner && !task.owner.person_id ? people.get(task.owner.name.toLowerCase()) : null;
    const { name, person_id: personId } = person ?? task.owner ?? { name: NOBODY, person_id: null };
    // "Speaker 2" is someone else in every meeting
    const key = personId ?? (!task.owner || isPerson(name) ? `name ${name.toLowerCase()}` : `${name} ${task.meeting?.id}`);
    const group = groups.get(key) ?? { key, title: name, tasks: [], personId };
    group.tasks.push(task);
    groups.set(key, group);
  }
  const isNobody = ({ tasks: [{ owner }] }: TaskGroup) => Number(owner === null);
  return [...groups.values()].sort((one, other) => isNobody(one) - isNobody(other) || one.title.localeCompare(other.title));
}

/** When something was done, the newest first */
export function byDoneDay(tasks: Task[], now = new Date()): TaskGroup[] {
  const done = tasks.map((task) => ({ task, started: task.done_at })).sort((one, other) => Date.parse(other.started ?? '') - Date.parse(one.started ?? ''));
  return groupByDay(done, now).map(({ day, items }) => ({ key: day, title: day, tasks: items.map(({ task }) => task) }));
}

/** Those with all words of a search in the text, in the names or in the title of the meeting */
export function findTasks(tasks: Task[], search: string): Task[] {
  const words = search.toLowerCase().split(/\s+/).filter(Boolean);
  return tasks.filter(({ text, owner, for_whom, meeting }) => {
    const all = [text, owner?.name, for_whom?.name, meeting?.title].join('\n').toLowerCase();
    return words.every((word) => all.includes(word));
  });
}

/** With the task as it is now */
export const withTask = (tasks: Task[], task: Task) => tasks.flatMap((one) => (one.id !== task.id ? one : task.state === 'removed' ? [] : task));
