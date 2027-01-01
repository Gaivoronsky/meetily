import React, { useEffect } from 'react';
import { ListChecks, Loader2, RefreshCw } from 'lucide-react';
import { toast } from 'sonner';
import { Pending } from '@/components/Meetings/EmptyState';
import { AddTask } from '@/components/Tasks/AddTask';
import { useTicked } from '@/components/Tasks/taskActions';
import { KeepsFocus, TaskList } from '@/components/Tasks/TaskList';
import { Button } from '@/components/ui/button';
import { type useMeetingTasks, useTasks } from '@/contexts/TasksContext';
import { asMessage } from '@/lib/messages';
import { type Task, TasksAPI, type TaskSearch } from '@/lib/tasks';
import { errorText } from '@/lib/utils';

const ask = (work: Promise<void>) => { work.catch((reason) => toast.error(...asMessage(errorText(reason)))); };

interface TasksPanelProps extends ReturnType<typeof useMeetingTasks> {
  meetingId: string;
  /** The panel is in the page also while it is closed */
  isOpen: boolean;
  /** There is a transcript, or at least notes */
  canFind: boolean;
  /** Who reads the transcript. Null if the user has not chosen a model */
  model: string | null;
  onShowLine: (lineId: string) => void;
}

/** Above the list, as long as it says something that the list does not */
function SearchState({ meetingId, search, isEmpty, canFind, model }: Pick<TasksPanelProps, 'meetingId' | 'canFind' | 'model'> & { search: TaskSearch; isEmpty: boolean }) {
  const find = () => ask(TasksAPI.find(meetingId));
  if (search.state === 'running') {
    return (
      <div className="flex items-center gap-2 text-ink-muted">
        <p role="status" className="flex min-w-0 flex-1 items-center gap-2"><Loader2 className="size-3.5 shrink-0 animate-spin" /> Looking for tasks...</p>
        <Button variant="secondary" size="sm" onClick={() => ask(TasksAPI.stopFinding(meetingId))}>Stop</Button>
      </div>
    );
  }
  if (search.state === 'failed') {
    return (
      <div role="alert" className="flex items-center gap-3 rounded-lg bg-danger-soft px-3 py-2 text-danger-ink">
        <p className="selectable min-w-0 flex-1 break-words">{search.error}</p>
        {canFind && <Button variant="secondary" size="sm" onClick={find}>Try again</Button>}
      </div>
    );
  }
  if (!isEmpty) return null;
  return (
    <div className="flex flex-col items-center gap-3 px-3 py-8 text-center">
      <ListChecks aria-hidden="true" strokeWidth={1.5} className="size-8 text-ink-faint" />
      {search.state === 'done' ? <p className="text-ink-muted">No tasks were found in this meeting.</p> : (
        <>
          <p className="max-w-sm text-balance text-ink-muted">
            {canFind
              ? `Find out who has agreed to do what, and until when.${model ? ` The transcript and your notes go to ${model} for this.` : ''}`
              : 'This meeting has no transcript and no notes, so there is nothing to find.'}
          </p>
          {canFind && <Button disabled={!model} onClick={find}><ListChecks /> Find tasks</Button>}
          {canFind && !model && <p className="text-xs text-warn-ink">Choose a model in Settings &gt; Summary first.</p>}
        </>
      )}
    </div>
  );
}

/** In the row above the panel, if there is no larger button in it */
export function TasksToolbar({ meetingId, found, canFind, model }: Pick<TasksPanelProps, 'meetingId' | 'found' | 'canFind' | 'model'>) {
  const wasLookedFor = found?.search.state === 'done';
  const canStart = wasLookedFor || (found?.search.state === 'never' && found.tasks.length > 0);
  if (!canStart || !canFind) return null;
  return (
    <Button
      variant="ghost" disabled={!model} title={model ? `The transcript and your notes go to ${model}. What you have changed stays as it is` : 'Choose a model in Settings > Summary first'}
      onClick={() => ask(TasksAPI.find(meetingId))}
    >
      <RefreshCw /> {wasLookedFor ? 'Look again' : 'Find tasks'}
    </Button>
  );
}

/** The tasks of a meeting: those of the user, those of the others, and what is done */
export function TasksPanel({ meetingId, isOpen, canFind, model, onShowLine, found, error, reload, show }: TasksPanelProps) {
  const { today } = useTasks();
  const { ticked, tick, forget } = useTicked(show);
  useEffect(() => { if (!isOpen) forget(); }, [isOpen, forget]);
  if (!found) return <Pending what="tasks" error={error} reload={reload} />;

  const { tasks, search } = found;
  const isOpenTask = ({ id, state }: Task) => (ticked.get(id)?.state ?? state) === 'open';
  const isOfUser = ({ owner }: Task) => owner?.is_user ?? false;
  const open = tasks.filter(isOpenTask);
  const groups = [
    { title: 'Yours', tasks: open.filter(isOfUser), hasOwner: false },
    { title: 'Others', tasks: open.filter((task) => !isOfUser(task)), hasOwner: true },
    { title: 'Done', tasks: tasks.filter((task) => !isOpenTask(task)), hasOwner: true },
  ];
  return (
    <KeepsFocus className="min-h-0 flex-1 space-y-5 overflow-y-auto px-5 pb-[calc(20px+var(--player,0px))] pt-1">
      <SearchState meetingId={meetingId} search={search} isEmpty={tasks.length === 0} canFind={canFind} model={model} />
      {groups.map(({ title, tasks: some, hasOwner }) => some.length > 0 && (
        <section key={title}>
          <h3 className="mx-1 mb-2 text-xs font-medium text-ink-muted">{title}</h3>
          <TaskList tasks={some} today={today} hasOwner={hasOwner} show={show} onTick={tick} onShowLine={onShowLine} />
        </section>
      ))}
      <AddTask meetingId={meetingId} />
    </KeepsFocus>
  );
}
