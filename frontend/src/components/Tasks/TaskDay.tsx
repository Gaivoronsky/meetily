import React, { useState } from 'react';
import { CalendarPlus } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover';
import { dayAfter, dayInShort, dayInWords, isOverdue, nextMonday, type Task, weekdayAndDay } from '@/lib/tasks';
import { cn } from '@/lib/utils';

const ITEM = 'flex w-full items-center justify-between gap-4 rounded-sm px-2 py-1 text-left text-sm hover:bg-raised focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring';

interface TaskDayProps {
  task: Task;
  today: string;
  /** In a row with one line */
  isShort?: boolean;
  /** null is no day */
  onChange: (day: string | null) => void;
}

/** Until when a task has to be done. Its window changes that */
export function TaskDay({ task, today, isShort = false, onChange }: TaskDayProps) {
  const [isOpen, setIsOpen] = useState(false);
  const { due_on: day, due_words: words } = task;
  const isLate = isOverdue(task, today);
  const choose = (next: string | null) => {
    setIsOpen(false);
    if (next !== day || words !== null) onChange(next);
  };
  const typeDay = (event: React.FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    choose((event.currentTarget.elements.namedItem('day') as HTMLInputElement).value);
  };

  return (
    <Popover open={isOpen} onOpenChange={setIsOpen}>
      <PopoverTrigger asChild>
        <button
          type="button" title={words ? `Said: “${words}”` : 'Change the day'} aria-label={day || words ? undefined : 'Add a day'}
          className={cn(
            'flex h-[18px] max-w-[140px] shrink-0 items-center rounded-sm px-1 tabular-nums hover:bg-raised focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring data-[state=open]:bg-raised',
            isShort ? 'text-xs' : 'text-ctl',
            isLate ? 'text-warn-ink' : 'text-ink-muted',
            !day && !words && 'opacity-0 group-hover:opacity-100 group-has-[:focus-visible]:opacity-100 data-[state=open]:opacity-100',
          )}
        >
          {isLate && <span className="sr-only">Overdue: </span>}
          {day || words ? <span className="truncate">{day ? (isShort ? dayInShort : dayInWords)(day, today) : words}</span> : <CalendarPlus aria-hidden="true" className="size-3.5" />}
        </button>
      </PopoverTrigger>
      <PopoverContent align="end" aria-label="Day" className="w-56 p-1">
        {[['Today', today], ['Tomorrow', dayAfter(today, 1)], ['Next Monday', nextMonday(today)]].map(([name, next]) => (
          <button key={name} type="button" className={ITEM} onClick={() => choose(next)}>
            {name} <span className="text-xs tabular-nums text-ink-muted">{weekdayAndDay(next)}</span>
          </button>
        ))}
        <form onSubmit={typeDay} className="my-1 flex gap-2 border-y px-2 py-2">
          <Input type="date" name="day" required aria-label="Another day" defaultValue={day ?? today} min="2000-01-01" max="2099-12-31" className="min-w-0 flex-1" />
          <Button type="submit" variant="outline">Set</Button>
        </form>
        <button type="button" className={ITEM} onClick={() => choose(null)}>No date</button>
      </PopoverContent>
    </Popover>
  );
}
