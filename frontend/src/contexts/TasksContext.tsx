import React, { createContext, useCallback, useContext, useEffect, useMemo, useState } from 'react';
import { useChanges, useLoaded } from '@/hooks/useLoaded';
import { dayOf, type Task, TASKS_CHANGED, TasksAPI, type TasksChanged, withTask } from '@/lib/tasks';

interface TasksContextType {
  /** Of all meetings. Null until they are loaded, and after an error */
  tasks: Task[] | null;
  error: string | null;
  reload: () => void;
  /** With a task as Rust has just answered, before all of them are read again */
  show: (task: Task) => void;
  /** "2027-01-08" */
  today: string;
}

const TasksContext = createContext<TasksContextType>({ tasks: null, error: null, reload() {}, show() {}, today: dayOf(new Date()) });

export const useTasks = () => useContext(TasksContext);

/** The tasks of all meetings, for the pages and for the number in the sidebar */
export function TasksProvider({ children }: { children: React.ReactNode }) {
  const { found: tasks, error, reload, change } = useLoaded(TasksAPI.list, useChanges(TASKS_CHANGED));
  const show = useCallback((task: Task) => change((all) => withTask(all, task)), [change]);
  // The app can be open for days, also beside another one. The same day again draws nothing
  const [today, setToday] = useState(() => dayOf(new Date()));
  useEffect(() => {
    const look = () => setToday(dayOf(new Date()));
    look();
    // Not one timer until midnight: it comes late if the Mac sleeps meanwhile
    const timer = setInterval(look, 60_000);
    window.addEventListener('focus', look);
    document.addEventListener('visibilitychange', look);
    return () => {
      clearInterval(timer);
      window.removeEventListener('focus', look);
      document.removeEventListener('visibilitychange', look);
    };
  }, [tasks]);

  const value = useMemo(() => ({ tasks, error, reload, show, today }), [tasks, error, reload, show, today]);
  return <TasksContext.Provider value={value}>{children}</TasksContext.Provider>;
}

/** The tasks of one meeting, also all that are done, and whether somebody has looked for them */
export function useMeetingTasks(meetingId: string) {
  const isHere = useCallback(({ meeting_id: changed }: TasksChanged) => changed === null || changed === meetingId, [meetingId]);
  const load = useCallback(() => TasksAPI.ofMeeting(meetingId), [meetingId]);
  const { found, error, reload, change } = useLoaded(load, useChanges(TASKS_CHANGED, isHere));
  const show = useCallback((task: Task) => change(({ tasks, search }) => ({ tasks: withTask(tasks, task), search })), [change]);
  return { found, error, reload, show };
}
