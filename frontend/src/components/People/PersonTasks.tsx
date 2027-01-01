import React from 'react';
import { useTicked } from '@/components/Tasks/taskActions';
import { KeepsFocus, TaskList } from '@/components/Tasks/TaskList';
import { useTasks } from '@/contexts/TasksContext';
import type { Person } from '@/lib/people';
import { byDay, type Task } from '@/lib/tasks';
import { PendingLine } from './SampleMeetings';

/** What was said is the main thing of the page, and it is below */
const TASKS_AT_ONCE = 5;

/** What a person has promised, and what others have promised to them. Nothing if all of that is done */
export function PersonTasks({ person: { id, name } }: { person: Person }) {
  const { tasks, error, reload, show, today } = useTasks();
  const { ticked, tick } = useTicked(show);
  if (error !== null) return <div className="mx-auto mb-5 max-w-[720px] px-1"><PendingLine what="tasks" error={error} reload={reload} /></div>;

  const open = (tasks ?? []).filter((task) => task.state === 'open' || ticked.has(task.id));
  const isOwner = ({ owner }: Task) => owner?.person_id === id;
  const soonest = (some: Task[]) => byDay(some, today).flatMap((group) => group.tasks);
  const own = soonest(open.filter(isOwner));
  const ofOthers = soonest(open.filter((task) => task.for_whom?.person_id === id && !isOwner(task)));
  if (own.length + ofOthers.length === 0) return null;

  const section = (title: string, some: Task[], isForThem: boolean) => some.length > 0 && (
    <section className="space-y-2">
      <h2 title={title} className="mx-1 truncate text-sm font-medium text-ink">{title}</h2>
      <TaskList tasks={some} most={TASKS_AT_ONCE} today={today} hasOwner={isForThem} hidesForWhom={isForThem} show={show} onTick={tick} />
    </section>
  );
  return (
    <KeepsFocus className="mx-auto mb-5 max-w-[720px] space-y-5">
      {section('Tasks', own, false)}
      {section(`For ${name}`, ofOthers, true)}
    </KeepsFocus>
  );
}
