import React from 'react';
import { Loader2 } from 'lucide-react';
import { Button } from '@/components/ui/button';

interface EmptyStateProps {
  title: string;
  description?: React.ReactNode;
  /** Buttons */
  children?: React.ReactNode;
}

/** Says why a list has nothing to show, and what to do. */
export function EmptyState({ title, description, children }: EmptyStateProps) {
  return (
    <div className="mx-auto flex max-w-sm flex-col items-center py-16 text-center">
      <p className="font-medium text-ink">{title}</p>
      {description && <p className="mt-1 text-ink-muted">{description}</p>}
      {children && <div className="mt-4 flex gap-2">{children}</div>}
    </div>
  );
}

interface PendingProps {
  /** Such as "meetings" */
  what: string;
  error: string | null;
  reload: () => void;
}

/** Stands for a list while it is being loaded, or when that failed. */
export function Pending({ what, error, reload }: PendingProps) {
  if (error === null) {
    return (
      // Usually it takes a moment: the text appears only if it takes longer
      <p role="status" className="flex items-center justify-center gap-2 py-16 text-ink-muted animate-in fade-in fill-mode-both delay-300">
        <Loader2 className="size-3.5 animate-spin" /> Loading {what}...
      </p>
    );
  }
  return (
    <EmptyState title={`Could not load the ${what}`} description={<span className="selectable break-words">{error}</span>}>
      <Button variant="secondary" onClick={reload}>Try again</Button>
    </EmptyState>
  );
}

export const MeetingsPending = (props: Omit<PendingProps, 'what'>) => <Pending what="meetings" {...props} />;
