import { useCallback, useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Button } from '@/components/ui/button';
import { Textarea } from '@/components/ui/textarea';

interface NotesPanelProps {
  meetingId: string;
  /** Also when they are loaded */
  onChange?: (notes: string) => void;
}

/** The notes of the user about a meeting. They are saved while they are written. */
export function NotesPanel({ meetingId, onChange }: NotesPanelProps) {
  /** null until they are loaded, so that nothing is written over them */
  const [notes, setNotes] = useState<string | null>(null);
  const [error, setError] = useState<{ message: string; retry: () => void } | null>(null);
  const unsaved = useRef<string | null>(null);

  const load = useCallback(async () => {
    try {
      const loaded = await invoke<string>('get_meeting_notes', { meetingId });
      setError(null);
      return loaded;
    } catch (reason) {
      setError({ message: `Could not load the notes: ${reason}`, retry: () => void load().then(setNotes) });
      return null;
    }
  }, [meetingId]);

  const save = useCallback(async () => {
    const text = unsaved.current;
    if (text === null) return;
    unsaved.current = null;
    try {
      await invoke('save_meeting_notes', { meetingId, notes: text });
      setError(null);
    } catch (reason) {
      // Unless there is something newer already
      unsaved.current ??= text;
      setError({ message: `The notes are not saved: ${reason}`, retry: () => void save() });
    }
  }, [meetingId]);

  useEffect(() => {
    let isCurrent = true;
    setNotes(null);
    void load().then((loaded) => { if (isCurrent) setNotes(loaded); });
    return () => {
      isCurrent = false;
      void save();
    };
  }, [load, save]);

  useEffect(() => {
    if (notes !== null) onChange?.(notes);
  }, [notes, onChange]);

  useEffect(() => {
    const later = setTimeout(save, 600);
    return () => clearTimeout(later);
  }, [notes, save]);

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-2 px-5 pb-[calc(20px+var(--player,0px))] pt-1">
      {error && (
        <p role="alert" className="selectable flex items-center gap-3 text-warn-ink">
          {error.message} <Button size="sm" variant="secondary" onClick={error.retry}>Try again</Button>
        </p>
      )}
      <Textarea
        aria-label="Your notes"
        placeholder="What was important to you? The next summary takes it into account."
        className="min-h-0 flex-1 resize-none text-[14px] leading-[21px]"
        disabled={notes === null}
        value={notes ?? ''}
        onChange={(event) => { unsaved.current = event.target.value; setNotes(event.target.value); }}
        onBlur={save}
      />
      <p className="text-xs text-ink-muted">The notes are not in the shared or saved file. The models that write the summary and look for tasks get them, so both can mention them.</p>
    </div>
  );
}
