'use client';

import React from 'react';
import { Pencil } from 'lucide-react';
import { useEditable } from '@/hooks/useEditable';
import { cn } from '@/lib/utils';

interface EditableTitleProps {
  title: string;
  /** Rejects if the title was not saved: the text stays in the field */
  onSave: (title: string) => void | Promise<void>;
  /** What the field is called for a screen reader */
  label: string;
  className?: string;
}

/** A title that becomes a field when it is clicked */
export function EditableTitle({ title, onSave, label, className }: EditableTitleProps) {
  const { draft, buttonProps, fieldProps } = useEditable(title, onSave);

  if (draft === null) {
    return (
      <button
        {...buttonProps}
        type="button"
        title={title}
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
  return (
    <input
      {...fieldProps}
      aria-label={label}
      placeholder={label}
      className={cn(
        'w-full max-w-2xl rounded-sm border border-line-strong bg-[var(--field)] px-1 placeholder:text-ink-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring aria-[invalid=true]:ring-danger-ink',
        className,
      )}
    />
  );
}
