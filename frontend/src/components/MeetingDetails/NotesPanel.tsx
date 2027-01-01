import { useCallback, useEffect, useRef, useState } from 'react';
import { Copy, Info } from 'lucide-react';
import { invoke } from '@tauri-apps/api/core';
import { NotesEditor } from '@/components/Notes/NotesEditor';
import { Button } from '@/components/ui/button';
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover';

const READERS = 'The notes are not in the shared or saved file. The models that write the summary and look for tasks get them, so both can mention them.';

const PLACEHOLDER = (
  <>
    <p>What was important to you? The next summary takes it into account.</p>
    <p className="mt-2 text-xs">{READERS}</p>
  </>
);

/** Beside the title */
export function NotesReaders() {
  return (
    <Popover>
      <PopoverTrigger asChild>
        <Button variant="ghost" size="icon" title="Who gets the notes" aria-label="Who gets the notes"><Info /></Button>
      </PopoverTrigger>
      <PopoverContent align="start" aria-label="Who gets the notes" className="text-xs">{READERS}</PopoverContent>
    </Popover>
  );
}

/** In the row above the notes */
export function NotesToolbar({ hasNotes, onCopy }: { hasNotes: boolean; onCopy: () => void }) {
  return <Button variant="ghost" size="icon" title="Copy notes" aria-label="Copy notes" disabled={!hasNotes} onClick={onCopy}><Copy /></Button>;
}

interface NotesPanelProps {
  meetingId: string;
  /** Also when they are loaded */
  onChange?: (notes: string) => void;
  /** Goes to a second of the transcript. Missing if that has no times */
  onShowTime?: (second: number) => void;
}

/** The notes of the user about a meeting. They are saved while they are written. */
export function NotesPanel(props: NotesPanelProps) {
  // What waits to be saved belongs to one meeting
  return <NotesOfMeeting key={props.meetingId} {...props} />;
}

function NotesOfMeeting({ meetingId, onChange, onShowTime }: NotesPanelProps) {
  /** As they were loaded. null until then, so that nothing is written over them */
  const [loaded, setLoaded] = useState<string | null>(null);
  const [error, setError] = useState<{ message: string; retry: () => void } | null>(null);
  const unsaved = useRef<string | null>(null);
  /** What was loaded or saved last. If more is stored by then, the meeting was continued, and Rust keeps what that has added */
  const stored = useRef('');
  const later = useRef<ReturnType<typeof setTimeout>>();
  /** One after the other, so that an older text never comes last */
  const saving = useRef(Promise.resolve());

  const load = useCallback(async () => {
    try {
      const notes = await invoke<string>('get_meeting_notes', { meetingId });
      stored.current = notes;
      setError(null);
      return notes;
    } catch (reason) {
      setError({ message: `Could not load the notes: ${reason}`, retry: () => void load().then(setLoaded) });
      return null;
    }
  }, [meetingId]);

  const save = useCallback(() => {
    clearTimeout(later.current);
    later.current = undefined;
    saving.current = saving.current.then(async () => {
      const text = unsaved.current;
      if (text === null) return;
      unsaved.current = null;
      try {
        await invoke('save_meeting_notes', { meetingId, notes: text, before: stored.current });
        stored.current = text;
        setError(null);
      } catch (reason) {
        // Unless there is something newer already
        unsaved.current ??= text;
        setError({ message: `The notes are not saved: ${reason}`, retry: () => void save() });
      }
    });
    return saving.current;
  }, [meetingId]);

  useEffect(() => {
    let isCurrent = true;
    void load().then((notes) => { if (isCurrent) setLoaded(notes); });
    return () => {
      isCurrent = false;
      void save();
    };
  }, [load, save]);

  useEffect(() => {
    if (loaded !== null) onChange?.(loaded);
  }, [loaded, onChange]);

  const change = useCallback((text: string) => {
    unsaved.current = text;
    onChange?.(text);
    // Not only when somebody stops to type: whoever quits loses what is not saved
    later.current ??= setTimeout(save, 600);
  }, [onChange, save]);

  return (
    <div className="flex min-h-0 flex-1 flex-col pt-1" onBlur={save}>
      {error && (
        <p role="alert" className="selectable flex items-center gap-3 px-5 pb-2 text-warn-ink">
          {error.message} <Button size="sm" variant="secondary" onClick={error.retry}>Try again</Button>
        </p>
      )}
      {/* The player would cover the line that is being written */}
      <div className="mb-[var(--player,0px)] min-h-0 flex-1 overflow-y-auto">
        {/* 20 px on both sides belong to the editor */}
        <div className="mx-auto h-full w-full max-w-[760px]">
          {loaded !== null && <NotesEditor text={loaded} placeholder={PLACEHOLDER} onChange={change} onShowTime={onShowTime} />}
        </div>
      </div>
    </div>
  );
}
