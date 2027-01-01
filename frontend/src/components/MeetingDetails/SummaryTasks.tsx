import React, { useEffect } from 'react';
import { ChevronRight, ListChecks, Loader2 } from 'lucide-react';
import { ask, useTicked } from '@/components/Tasks/taskActions';
import { KeepsFocus, TaskList } from '@/components/Tasks/TaskList';
import { Button } from '@/components/ui/button';
import { useTasks } from '@/contexts/TasksContext';
import { useTaskSettings } from '@/hooks/useTaskSettings';
import { type Task, TasksAPI, userFirst } from '@/lib/tasks';
import type { TasksPanelProps } from './TasksPanel';

/** The others are one click away */
const MOST = 5;

interface SummaryTasksProps extends Omit<TasksPanelProps, 'onShowLine' | 'error' | 'reload'> {
  /** Opens the side with all tasks of the meeting */
  onShowAll: () => void;
}

/** What is still to do after a meeting, in its summary. Nothing if there is nothing */
export function SummaryTasks({ meetingId, isOpen, canFind, model, found, show, onShowAll }: SummaryTasksProps) {
  const { today } = useTasks();
  const { settings } = useTaskSettings();
  const { ticked, tick, forget } = useTicked(show);
  useEffect(() => { if (!isOpen) forget(); }, [isOpen, forget]);
  if (!found) return null;

  const { tasks, search } = found;
  const isOpenTask = ({ state }: Task) => state === 'open';
  const open = tasks.filter(isOpenTask).length;
  const shown = userFirst(tasks.filter((task) => isOpenTask(ticked.get(task.id) ?? task)));
  const canStart = canFind && model !== null;
  // If the search is off, they are in the text. Whoever wants them as a list too finds the button under Tasks
  const offersToFind = search.state === 'never' && tasks.length === 0 && canStart && settings?.finds_tasks;
  if (shown.length === 0 && !offersToFind && !['running', 'failed'].includes(search.state)) return null;
  const find = () => ask(TasksAPI.find(meetingId));
  return (
    <KeepsFocus className="space-y-2 pb-3.5">
      {shown.length > 0 && (
        <section aria-label="Tasks">
          <div className="flex items-center justify-between">
            <h3 className="text-xs font-medium text-ink-muted">Tasks</h3>
            <Button variant="ghost" size="sm" className="-mr-2 gap-0.5 px-2 text-xs" title="Show all tasks of the meeting" onClick={onShowAll}>
              All{open > 0 && ` ${open}`} <ChevronRight />
            </Button>
          </div>
          <TaskList tasks={shown.slice(0, MOST)} today={today} hasOwner isShort show={show} onTick={tick} />
        </section>
      )}
      {search.state === 'running' && <p role="status" className="flex items-center gap-2 text-sm text-ink-muted"><Loader2 className="size-3.5 animate-spin" /> Looking for tasks...</p>}
      {search.state === 'failed' && (
        <div role="alert" className="flex items-center gap-3 text-sm text-ink-muted">
          <p className="min-w-0 flex-1 break-words">Could not look for tasks. {search.error}</p>
          {canStart && <Button variant="secondary" size="sm" onClick={find}>Try again</Button>}
        </div>
      )}
      {offersToFind && (
        <Button variant="secondary" size="sm" title={`The transcript and your notes go to ${model}`} onClick={find}><ListChecks /> Find tasks</Button>
      )}
    </KeepsFocus>
  );
}
