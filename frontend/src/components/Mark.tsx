import React from 'react';
import { cn } from '@/lib/utils';

/** The mark of the app next to small text, in its color. It is drawn on a grid of 14, so it is 14 or 28 px large. */
export function Mark({ className }: { className?: string }) {
  return (
    <svg aria-hidden="true" viewBox="0 0 14 14" fill="currentColor" className={cn('size-3.5 shrink-0', className)}>
      <path d="M3 10h-.2A2.8 2.8 0 0 1 0 7.2V2.8A2.8 2.8 0 0 1 2.8 0h4.4A2.8 2.8 0 0 1 10 2.8v4.4A2.8 2.8 0 0 1 7.2 10H7V8h.2a.8.8 0 0 0 .8-.8V2.8a.8.8 0 0 0-.8-.8H2.8a.8.8 0 0 0-.8.8v4.4a.8.8 0 0 0 .8.8H3Z" />
      <path d="M11 4h.2A2.8 2.8 0 0 1 14 6.8v4.4a2.8 2.8 0 0 1-2.8 2.8H6.8A2.8 2.8 0 0 1 4 11.2V6.8A2.8 2.8 0 0 1 6.8 4H7v2h-.2a.8.8 0 0 0-.8.8v4.4a.8.8 0 0 0 .8.8h4.4a.8.8 0 0 0 .8-.8V6.8a.8.8 0 0 0-.8-.8H11Z" />
    </svg>
  );
}

/** The mark for 64 px and more: with depth on dark, flat on light. */
export function LargeMark({ className }: { className?: string }) {
  return (
    <>
      {/* eslint-disable-next-line @next/next/no-img-element */}
      <img src="/logo-3d.png" alt="" draggable={false} className={cn('hidden size-16 shrink-0 dark:block', className)} />
      {/* eslint-disable-next-line @next/next/no-img-element */}
      <img src="/logo-flat.svg" alt="" draggable={false} className={cn('size-16 shrink-0 dark:hidden', className)} />
    </>
  );
}
