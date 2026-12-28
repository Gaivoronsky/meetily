import { useState } from 'react';
import { Textarea } from '@/components/ui/textarea';
import { keepRecordingNotes, readRecordingNotes } from '@/lib/recordingNotes';

/** For what the user wants to remember while something is recorded. The meeting gets it when it is saved. */
export function RecordingNotes() {
  const [notes, setNotes] = useState(readRecordingNotes);
  return (
    <div className="mx-auto w-full max-w-[720px] shrink-0 px-5 pb-3 pl-7">
      <Textarea
        aria-label="Your notes"
        placeholder="Your notes. The summary takes them into account."
        // Grows with the text, where the web view can do that
        className="max-h-40 min-h-9 resize-none [field-sizing:content]"
        rows={1}
        value={notes}
        onChange={(event) => { setNotes(event.target.value); keepRecordingNotes(event.target.value); }}
      />
    </div>
  );
}
