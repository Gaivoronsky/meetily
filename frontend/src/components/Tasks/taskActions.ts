import { useCallback, useEffect, useState } from 'react';
import { toast } from 'sonner';
import { useTasks } from '@/contexts/TasksContext';
import { asMessage } from '@/lib/messages';
import { type Task, TasksAPI } from '@/lib/tasks';
import { errorText } from '@/lib/utils';

/** For what only begins something. If it does not begin, the user reads why */
export const ask = (work: Promise<void>) => { work.catch((reason) => toast.error(...asMessage(errorText(reason)))); };

/** Shows a task as it is after a change. False if that did not work: the user has read why then */
export async function changeTask(changed: Promise<Task>, show: (task: Task) => void): Promise<boolean> {
  try {
    show(await changed);
    return true;
  } catch (reason) {
    toast.error(...asMessage(errorText(reason)));
    return false;
  }
}

export async function removeTask({ id, state }: Task, show: (task: Task) => void) {
  if (!await changeTask(TasksAPI.setState(id, 'removed'), show)) return;
  toast.info('Task removed', { duration: 8000, action: { label: 'Undo', onClick: () => void changeTask(TasksAPI.setState(id, state), show) } });
}

const NONE = new Map<string, Task>();

/**
 * A task that is ticked off stays in its list, so that a wrong click can be taken back. `ticked` has those tasks as they were
 * before, until `forget` or the next day.
 */
export function useTicked(show: (task: Task) => void) {
  const [ticked, setTicked] = useState(NONE);
  const tick = useCallback((task: Task) => {
    setTicked((before) => (before.has(task.id) ? before : new Map(before).set(task.id, task)));
    void changeTask(TasksAPI.setState(task.id, task.state === 'done' ? 'open' : 'done'), show);
  }, [show]);
  const forget = useCallback(() => setTicked(NONE), []);
  const { today } = useTasks();
  useEffect(forget, [forget, today]);
  return { ticked, tick, forget };
}
