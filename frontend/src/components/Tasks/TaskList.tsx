import React, { useEffect, useRef, useState } from 'react';
import { Button } from '@/components/ui/button';
import type { Task } from '@/lib/tasks';
import { TaskRow, type TaskRowProps } from './TaskRow';

interface TaskListProps extends Omit<TaskRowProps, 'task'> {
  tasks: Task[];
  /** The others come only if the user wants them */
  most?: number;
}

/** A card with tasks. Inside of `KeepsFocus` */
export function TaskList({ tasks, most = Infinity, ...rest }: TaskListProps) {
  const [areAllShown, setAreAllShown] = useState(false);
  const shown = areAllShown ? tasks : tasks.slice(0, most);
  const list = useRef<HTMLUListElement>(null);
  useEffect(() => {
    // The button that had it is gone
    if (areAllShown) list.current?.children[most]?.querySelector('input')?.focus();
  }, [areAllShown]);
  return (
    <div className="overflow-hidden rounded-card border border-line bg-card">
      <ul ref={list} className="[&>*+*]:border-t">{shown.map((task) => <TaskRow key={task.id} task={task} {...rest} />)}</ul>
      {shown.length < tasks.length && (
        <div className="border-t px-2 py-1.5"><Button variant="ghost" size="sm" onClick={() => setAreAllShown(true)}>Show all {tasks.length}</Button></div>
      )}
    </div>
  );
}

const PARTS = 'a, button, input, textarea';
/** Null for what is in a menu or a window, which are not in the row */
const rowOf = (part: Element) => part.closest<HTMLElement>('[data-task]');
const partsOf = (row: HTMLElement) => Array.from(row.querySelectorAll<HTMLElement>(PARTS));

/**
 * A row with the focus can go, or move to another group, for example with another day. Then the same part of it there gets
 * the focus, or that of the row that has taken its place.
 */
export function KeepsFocus({ children, className }: { children: React.ReactNode; className?: string }) {
  const area = useRef<HTMLDivElement>(null);
  /** The part of a row that had the focus last, also while its menu is open */
  const last = useRef<{ target: HTMLElement; id: string; row: number; part: number } | null>(null);
  const rows = () => Array.from(area.current?.querySelectorAll<HTMLElement>('[data-task]') ?? []);

  useEffect(() => {
    if (!area.current || !last.current || last.current.target.isConnected || document.activeElement !== document.body) return;
    const { id, row, part } = last.current;
    last.current = null;
    const now = rows();
    const next = now.find((one) => one.id === id) ?? now[Math.min(row, now.length - 1)];
    (next ? partsOf(next)[part] : area.current.querySelector<HTMLElement>('input'))?.focus();
  });

  return (
    <div
      ref={area} className={className}
      onFocus={({ target }) => {
        const row = rowOf(target);
        if (row) last.current = { target, id: row.id, row: rows().indexOf(row), part: partsOf(row).indexOf(target) };
      }}
      // The user has clicked elsewhere. If the row goes, there is no blur, and if another app comes in front, the row still has it
      onBlur={({ target, relatedTarget }) => { if (!relatedTarget && rowOf(target) && target !== document.activeElement) last.current = null; }}
    >
      {children}
    </div>
  );
}
