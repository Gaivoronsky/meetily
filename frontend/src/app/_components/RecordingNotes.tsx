import { useState } from 'react';
import { MicOff } from 'lucide-react';
import { continuedMeeting } from '@/lib/continueMeeting';
import { keepRecordingNotes, readRecordingNotes } from '@/lib/recordingNotes';
import { keepRecordingTitle, readRecordingTitle } from '@/lib/recordingTitle';
import { cn } from '@/lib/utils';
import { useMicrophoneSilence } from './useMicrophoneSilence';

// They have no frame, and the caret shows where one types
const FIELD = 'w-full bg-transparent placeholder:text-ink-muted focus-visible:outline-none';

interface RecordingNotesProps {
  /** Name of the microphone, as long as it records */
  microphone?: string;
  /** The meeting gets both now, or has them already */
  isReadOnly: boolean;
}

/** The name of the microphone, or that it sends nothing. The recording window says that too, but makes room for this page */
function Microphone({ name }: { name: string }) {
  const isSilent = useMicrophoneSilence();
  return (
    <p role="status" title={name} className={cn('flex items-center gap-1.5 text-xs', isSilent ? 'text-warn-ink' : 'text-ink-muted')}>
      {isSilent && <MicOff aria-hidden="true" className="size-3.5 shrink-0" />}
      <span className="truncate">{isSilent ? 'Microphone silent' : name}</span>
    </p>
  );
}

/** The left half of the page: the title, and what the user wants to remember. The meeting gets both when it is saved. */
export function RecordingNotes({ microphone, isReadOnly }: RecordingNotesProps) {
  // Read once: it is forgotten when the parts are joined, and the page can still be there
  const [continued] = useState(continuedMeeting);
  const [title, setTitle] = useState(() => continued?.title ?? readRecordingTitle());
  const [notes, setNotes] = useState(readRecordingNotes);
  return (
    <section aria-label="Title and notes" className="flex min-w-0 flex-1 flex-col">
      {/* The light of the voices is below the name of the microphone */}
      <div className="mx-auto flex min-h-0 w-full max-w-[776px] flex-1 flex-col gap-3 px-7 pb-9 pt-6">
        <input
          aria-label="Meeting title"
          placeholder={isReadOnly ? undefined : 'Meeting title'}
          className={cn(FIELD, 'shrink-0 truncate text-xl font-semibold')}
          readOnly={isReadOnly || continued !== null}
          value={title}
          onChange={(event) => { setTitle(event.target.value); keepRecordingTitle(event.target.value); }}
        />
        <textarea
          aria-label="Your notes"
          placeholder={isReadOnly ? undefined : 'Your notes. The summary takes them into account.'}
          className={cn(FIELD, 'min-h-0 flex-1 resize-none text-sm leading-5 text-ink-soft')}
          readOnly={isReadOnly}
          value={notes}
          onChange={(event) => { setNotes(event.target.value); keepRecordingNotes(event.target.value); }}
        />
        {microphone && <Microphone name={microphone} />}
      </div>
    </section>
  );
}
