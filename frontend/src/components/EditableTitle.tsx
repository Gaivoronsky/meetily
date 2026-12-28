'use client';

import React, { useEffect, useRef, useState } from 'react';
import { Pencil } from 'lucide-react';
import { cn } from '@/lib/utils';

interface EditableTitleProps {
  title: string;
  /** Rejects if the title was not saved: the text stays in the field */
  onSave: (title: string) => void | Promise<void>;
  /** What the field is called for a screen reader */
  label: string;
  className?: string;
}

/** A title that becomes a field when it is clicked. Enter and a click elsewhere save, Escape cancels. */
export function EditableTitle({ title, onSave, label, className }: EditableTitleProps) {
  const [draft, setDraft] = useState<string | null>(null);
  const isEditing = draft !== null;
  const buttonRef = useRef<HTMLButtonElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const isKeyboard = useRef(false);

  // Enter and Escape remove the field that has the focus
  useEffect(() => {
    if (!isEditing && isKeyboard.current) buttonRef.current?.focus();
    isKeyboard.current = false;
  }, [isEditing]);

  // A press on a part that moves the window does not take the focus from the field
  useEffect(() => {
    if (!isEditing) return;
    const finish = (event: PointerEvent) => {
      if (event.target !== inputRef.current) inputRef.current?.blur();
    };
    document.addEventListener('pointerdown', finish);
    return () => document.removeEventListener('pointerdown', finish);
  }, [isEditing]);

  if (draft === null) {
    return (
      <button
        ref={buttonRef}
        type="button"
        title={title}
        onClick={() => setDraft(title)}
        className={cn(
          'group/title flex max-w-full items-center gap-1.5 rounded-sm border border-transparent px-1 text-left hover:bg-hover focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring',
          className,
        )}
      >
        <span className="truncate">{title}</span>
        <Pencil
          aria-hidden="true"
          className="size-3 shrink-0 text-ink-muted opacity-0 group-hover/title:opacity-100 group-focus-visible/title:opacity-100"
        />
      </button>
    );
  }

  const isEmpty = !draft.trim();
  const save = async () => {
    const next = draft.trim();
    try {
      if (next && next !== title) await onSave(next);
      setDraft(null);
    } catch {
      // The caller has shown the reason
    }
  };
  return (
    <input
      ref={inputRef}
      autoFocus
      value={draft}
      aria-label={label}
      aria-invalid={isEmpty}
      placeholder={label}
      onFocus={(event) => event.target.select()}
      onChange={(event) => setDraft(event.target.value)}
      onBlur={save}
      onKeyDown={(event) => {
        if (event.key === 'Escape') {
          isKeyboard.current = true;
          setDraft(null);
        }
        // Enter also confirms a word in some input methods
        if (event.key === 'Enter' && !isEmpty && !event.nativeEvent.isComposing) {
          isKeyboard.current = true;
          // Otherwise the same key press clicks the button that takes the place of the field
          event.preventDefault();
          event.currentTarget.blur();
        }
      }}
      className={cn(
        'w-full max-w-2xl rounded-sm border border-line-strong bg-[var(--field)] px-1 placeholder:text-ink-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring aria-[invalid=true]:ring-danger-ink',
        className,
      )}
    />
  );
}
