import { memo, type ReactNode, useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { BlockNoteView } from '@blocknote/shadcn';
import { PassTabs } from '@/components/shared/PassTabs';
import { useTheme } from '@/lib/theme';
import { NoteLines } from './noteLines';
import '@blocknote/shadcn/style.css';

export interface NotesEditorProps {
  /** Read once: later the editor knows better */
  text: string;
  /** As long as there is nothing else */
  placeholder: ReactNode;
  isReadOnly?: boolean;
  /** The second of the recording that goes on, for new lines */
  now?: () => number | null;
  /** Where the cursor was in the field that was here before, if that had the focus: its line, and how many letters are behind it there */
  caret?: [line: number, behind: number] | null;
  onChange: (text: string) => void;
  /** Goes to a second of the transcript. Without it the times are plain text */
  onShowTime?: (second: number) => void;
}

const noTime = () => null;

/**
 * The notes of a meeting, also of one that is being recorded: lists, small headings, boxes to tick, and the time of a line.
 * It is as high as its parent, and one can click anywhere below the text. Nothing in it works while nobody types.
 */
export const NotesEditor = memo(function NotesEditor({ text, placeholder, isReadOnly = false, now = noTime, caret, onChange, onShowTime }: NotesEditorProps) {
  const [notes] = useState(() => new NoteLines(text, 'Your notes'));
  const [isEmpty, setIsEmpty] = useState(text === '');
  const last = useRef(text);
  notes.now = now;
  notes.onShowTime = onShowTime;
  const canShowTime = onShowTime !== undefined;
  useLayoutEffect(() => { for (const line of notes.views) line.draw(); }, [notes, canShowTime]);

  const change = useCallback(() => {
    setIsEmpty(notes.isEmpty());
    const written = notes.text();
    if (written === last.current) return;
    last.current = written;
    onChange(written);
  }, [notes, onChange]);
  // Not with the property of the view, which would make a new page of the same text and forget who listens
  useEffect(() => { notes.editor.isEditable = !isReadOnly; }, [notes, isReadOnly]);
  useEffect(() => {
    if (caret) notes.focus(...caret);
    // Only at the beginning
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [notes]);

  return (
    <PassTabs takesTab={() => notes.takesTab()} className="relative grid min-h-full grid-cols-[minmax(0,1fr)]">
      {isEmpty && !isReadOnly && <div className="pointer-events-none absolute inset-x-[var(--notes-side,20px)] top-0.5 text-sm leading-5 text-ink-muted">{placeholder}</div>}
      <BlockNoteView
        editor={notes.editor} onChange={change} theme={useTheme()} sideMenu={false} formattingToolbar={false} linkToolbar={false} slashMenu={false}
        emojiPicker={false} filePanel={false} tableHandles={false} comments={false}
      />
    </PassTabs>
  );
});
