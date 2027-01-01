import { useCallback, useEffect, useRef, useState } from 'react';
import { flushSync } from 'react-dom';
import { loadedNotesEditor, loadNotesEditor } from '@/components/Notes/loadNotesEditor';
import { useRecordingState } from '@/contexts/RecordingStateContext';
import { notesBegunAt } from '@/lib/notesText';
import { keepRecordingNotes, readRecordingNotes } from '@/lib/recordingNotes';

const PLACEHOLDER = 'Your notes. The summary takes them into account.';

/**
 * The notes while something is recorded. This is drawn again every second, and the editor is not: all that it gets stays the
 * same. Until its file is there a plain field takes what is typed, and hands it over with the cursor.
 */
export function NotesField({ isReadOnly }: { isReadOnly: boolean }) {
  const { isRecording, isStopping, activeDuration } = useRecordingState();
  const second = useRef<number | null>(null);
  second.current = isRecording && !isStopping ? activeDuration ?? 0 : null;
  const now = useCallback(() => second.current, []);

  const [text, setText] = useState(readRecordingNotes);
  const [caret, setCaret] = useState<[line: number, behind: number] | null>(null);
  const [Editor, setEditor] = useState(loadedNotesEditor);
  const field = useRef<HTMLTextAreaElement>(null);
  const isComposing = useRef(false);
  /** All of it was typed here, so these lines have begun now */
  const isNew = useRef(text === '');
  useEffect(() => {
    if (Editor) return;
    let isGone = false;
    const change = (loaded: Awaited<ReturnType<typeof loadNotesEditor>>) => {
      if (isGone) return;
      const { value, selectionEnd } = field.current!;
      // Its word would be lost
      if (isComposing.current) {
        setTimeout(change, 100, loaded);
        return;
      }
      const typed = isNew.current && value && second.current !== null ? notesBegunAt(value, second.current) : value;
      if (typed !== value) keepRecordingNotes(typed);
      // At once: the next key is for the editor
      flushSync(() => {
        if (document.activeElement === field.current) {
          const before = value.slice(0, selectionEnd).split('\n');
          setCaret([before.length - 1, value.slice(selectionEnd).split('\n', 1)[0].length]);
        }
        setText(typed);
        setEditor(() => loaded);
      });
    };
    loadNotesEditor().then(change, (error) => console.error('The editor of the notes did not load:', error));
    return () => { isGone = true; };
  }, [Editor]);

  if (Editor) return <Editor text={text} placeholder={PLACEHOLDER} isReadOnly={isReadOnly} now={now} caret={caret} onChange={keepRecordingNotes} />;
  return (
    <textarea
      ref={field}
      aria-label="Your notes"
      placeholder={isReadOnly ? undefined : PLACEHOLDER}
      className="block h-full w-full resize-none bg-transparent py-0.5 text-sm leading-5 placeholder:text-ink-muted focus-visible:outline-none"
      readOnly={isReadOnly}
      value={text}
      onCompositionStart={() => { isComposing.current = true; }}
      onCompositionEnd={() => { isComposing.current = false; }}
      onChange={(event) => { setText(event.target.value); keepRecordingNotes(event.target.value); }}
    />
  );
}
