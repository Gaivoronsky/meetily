import React, { useState } from 'react';
import { Plus } from 'lucide-react';
import { toast } from 'sonner';
import { asMessage } from '@/lib/messages';
import { MOST_LETTERS, TasksAPI } from '@/lib/tasks';
import { errorText } from '@/lib/utils';

/** Adds tasks of the user, one after another */
export function AddTask({ meetingId }: { meetingId: string | null }) {
  const [text, setText] = useState('');
  const add = async (event: React.FormEvent) => {
    event.preventDefault();
    if (!text.trim()) return;
    // At once: the next one can be typed already
    setText('');
    try {
      await TasksAPI.add({ text, meetingId, owner: { kind: 'user' }, dueOn: null });
    } catch (reason) {
      setText((next) => next || text);
      toast.error(...asMessage(errorText(reason)));
    }
  };
  return (
    <form onSubmit={add} className="relative rounded-card border border-line bg-card">
      <Plus aria-hidden="true" className="absolute left-4 top-[15px] size-4 text-ink-muted" />
      <input
        aria-label="Add a task" placeholder="Add a task" maxLength={MOST_LETTERS} value={text} onChange={(event) => setText(event.target.value)}
        className="h-11 w-full rounded-card bg-transparent pl-11 pr-4 placeholder:text-ink-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring"
      />
    </form>
  );
}
