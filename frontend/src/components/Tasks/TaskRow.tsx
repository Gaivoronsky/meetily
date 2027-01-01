import React, { memo } from 'react';
import Link from 'next/link';
import { Check } from 'lucide-react';
import { useEditable } from '@/hooks/useEditable';
import { MOST_LETTERS, type Task, TasksAPI } from '@/lib/tasks';
import { formatDuration } from '@/lib/time';
import { cn } from '@/lib/utils';
import { changeTask } from './taskActions';
import { TaskDay } from './TaskDay';
import { TaskMenu } from './TaskMenu';

function TaskText({ text, isDone, isShort, onSave }: { text: string; isDone: boolean; isShort: boolean; onSave: (text: string) => Promise<void> }) {
  const { draft, buttonProps, fieldProps } = useEditable(text, onSave);
  // Both at the same place, so that nothing moves when one becomes the other
  const look = '-mx-1 rounded-sm px-1 text-sm [overflow-wrap:anywhere]';
  if (draft === null) {
    return (
      <button
        {...buttonProps} type="button" title={isShort ? text : 'Change the text'}
        className={cn(look, isShort && 'truncate', 'block max-w-full cursor-text text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring', isDone ? 'text-ink-muted line-through' : 'text-ink')}
      >
        {text}
      </button>
    );
  }
  return (
    // The field is as high as its text, which is below it
    <div className={cn(look, 'grid bg-[var(--field)] ring-1 ring-line-strong focus-within:ring-2 focus-within:ring-ring has-[[aria-invalid=true]]:ring-danger-ink')}>
      <span aria-hidden="true" className="invisible whitespace-pre-wrap [grid-area:1/1]">{draft} </span>
      <textarea {...fieldProps} rows={1} maxLength={MOST_LETTERS} aria-label="Text of the task" className="resize-none overflow-hidden bg-transparent outline-none [grid-area:1/1]" />
    </div>
  );
}

const LINK = 'rounded-sm hover:text-ink hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring';

export interface TaskRowProps {
  task: Task;
  today: string;
  /** Says who has to do it, where that is not clear from the place of the row */
  hasOwner?: boolean;
  /** One line, where the tasks are not the only thing: without the place, the person it is for, and the menu. Without a name it is the user's */
  isShort?: boolean;
  /** Everything here is for the same person */
  hidesForWhom?: boolean;
  /** With the task as it is after a change */
  show: (task: Task) => void;
  /** Done, or open again */
  onTick: (task: Task) => void;
  /** Before the page of its meeting opens */
  onOpen?: (task: Task) => void;
  /** Goes to a line of the transcript that is beside the row. Without it there is a link to the meeting */
  onShowLine?: (lineId: string) => void;
}

/** A task, in every list the same. It is changed in its place. */
export const TaskRow = memo(function TaskRow({ task, today, hasOwner = false, isShort = false, hidesForWhom = false, show, onTick, onOpen, onShowLine }: TaskRowProps) {
  const { id, text, owner, for_whom: forWhom, meeting, said_at: saidAt, line_id: lineId, quote } = task;
  const isDone = task.state === 'done';
  const whose = hasOwner && !(isShort && owner?.is_user) && (owner?.name ?? (!isDone && 'Nobody yet'));
  const people = [
    whose,
    !hidesForWhom && forWhom && `for ${forWhom.is_user ? 'you' : forWhom.name}`,
  ].filter(Boolean).join(' · ');
  const time = saidAt !== null && lineId !== null ? formatDuration(saidAt) : null;

  let place: React.ReactNode = null;
  if (onShowLine) {
    place = lineId && <button type="button" title={quote ?? undefined} onClick={() => onShowLine(lineId)} className={cn(LINK, 'shrink-0 tabular-nums')}>{time ?? 'Show in the transcript'}</button>;
  } else if (meeting) {
    const title = meeting.title.trim() || 'Untitled meeting';
    place = (
      <Link
        // There are too many of them to load each in advance
        prefetch={false}
        href={`/meeting-details?id=${meeting.id}${lineId ? `&line=${lineId}` : '&from=tasks'}`} title={quote ?? title} onClick={() => onOpen?.(task)}
        className={cn(LINK, 'flex min-w-0')}
      >
        <span className="truncate">{title}</span>
        {time && <span className="shrink-0 whitespace-pre tabular-nums">{` · ${time}`}</span>}
      </Link>
    );
  }
  const change = (...args: Parameters<typeof TasksAPI.change>) => changeTask(TasksAPI.change(...args), show);
  const circle = (
    // Larger than it looks, so that it is easy to hit
    <label className="relative mt-px flex before:absolute before:-inset-2">
      <input
        type="checkbox" checked={isDone} aria-label={text} onChange={() => onTick(task)}
        className="peer size-4 appearance-none rounded-full border-[1.5px] border-ink-muted checked:border-brand checked:bg-brand hover:border-ink checked:hover:border-brand focus-visible:[outline-style:solid] focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring"
      />
      <Check aria-hidden="true" strokeWidth={3.5} className="pointer-events-none absolute inset-0 m-auto size-2.5 text-white opacity-0 peer-checked:opacity-100" />
    </label>
  );
  const words = <TaskText text={text} isDone={isDone} isShort={isShort} onSave={async (next) => { if (!await change(id, { text: next })) throw new Error('not saved'); }} />;
  const until = <TaskDay task={task} today={today} isShort={isShort} onChange={(dueOn) => void change(id, { dueOn })} />;
  const LOOK = 'group flex items-start hover:bg-hover has-[[data-state=open]]:bg-hover';

  if (isShort) {
    const hasDay = task.due_on !== null || task.due_words !== null;
    return (
      // The same task is in the page a second time, in the list of the meeting
      <li id={`short-${id}`} data-task className={cn(LOOK, 'gap-2.5 px-3 py-2')}>
        {circle}
        <div className="min-w-0 flex-1">{words}</div>
        <div className="flex max-w-[45%] shrink-0 items-center text-xs leading-[18px] text-ink-muted">
          {whose && <span title={whose} className="truncate">{whose}</span>}
          {whose && hasDay && <span aria-hidden="true" className="whitespace-pre"> ·</span>}
          {hasDay && <div className="-mr-1 shrink-0">{until}</div>}
        </div>
      </li>
    );
  }
  return (
    // As high with one line as with two
    <li id={id} data-task className={cn(LOOK, 'gap-3 px-4', people || place ? 'py-2' : 'py-4')}>
      {circle}
      <div className="min-w-0 flex-1">
        {words}
        {(people || place) && (
          <p className="mt-0.5 flex min-w-0 text-xs text-ink-muted">
            {people && <span title={people} className={cn('truncate', place && 'max-w-[60%] shrink-0')}>{people}</span>}
            {people && place && <span aria-hidden="true" className="whitespace-pre"> · </span>}
            {place}
          </p>
        )}
      </div>
      {until}
      <TaskMenu task={task} show={show} />
    </li>
  );
});
