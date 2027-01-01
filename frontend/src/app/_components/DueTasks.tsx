import React from 'react';
import Link from 'next/link';
import { ChevronRight } from 'lucide-react';
import { useTicked } from '@/components/Tasks/taskActions';
import { KeepsFocus, TaskList } from '@/components/Tasks/TaskList';
import { Button } from '@/components/ui/button';
import { useTasks } from '@/contexts/TasksContext';
import { dueOfUser } from '@/lib/tasks';

const MOST = 3;

/** What the user has to do today, or should have done before. Nothing without such a task */
export function DueTasks() {
  const { tasks, show, today } = useTasks();
  const { ticked, tick } = useTicked(show);
  // Those that were ticked off here stay, as they were, and take no place from the others
  const all = dueOfUser((tasks ?? []).map((task) => ticked.get(task.id) ?? task), today);
  const next = all.filter(({ id }) => !ticked.has(id)).slice(0, MOST);
  const due = all.filter((task) => ticked.has(task.id) || next.includes(task));
  if (due.length === 0) return null;
  const now = new Map(tasks?.map((task) => [task.id, task]));
  return (
    <section>
      <div className="mb-3 flex items-center justify-between">
        <h2 className="font-semibold">Due</h2>
        <Button asChild variant="ghost" size="sm" className="-mr-2 text-ink-muted">
          <Link href="/tasks">All tasks <ChevronRight /></Link>
        </Button>
      </div>
      <KeepsFocus><TaskList tasks={due.map((task) => now.get(task.id) ?? task)} today={today} show={show} onTick={tick} /></KeepsFocus>
    </section>
  );
}
