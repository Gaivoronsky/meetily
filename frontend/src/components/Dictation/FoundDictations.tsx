import React from 'react';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { dictationsInWords, leftOutInWords, type FoundDictations as Found } from '@/lib/dictation';

const PARTS: Record<Found['columns'][number]['part'], string> = {
  text: 'Text', spoken: 'As it was spoken', time: 'Time', program: 'Program', mode: 'Mode', length: 'Length',
};

const day = (time: string) => new Date(time).toLocaleDateString('en-US', { month: 'short', day: 'numeric', year: 'numeric' });

function period({ first, last }: Found): string | null {
  if (!first || !last) return null;
  return day(first) === day(last) ? `From ${day(first)}.` : `From ${day(first)} to ${day(last)}.`;
}

interface FoundDictationsProps {
  /** Rust has read them, but they are not in the history yet */
  found: Found | null;
  isOpen: boolean;
  isBusy: boolean;
  onAdd: () => void;
  onCancel: () => void;
}

/** Every program names its columns in another way. So the user sees what was understood before anything is added. */
export function FoundDictations({ found, isOpen, isBusy, onAdd, onCancel }: FoundDictationsProps) {
  if (!found) return null;
  const isEmpty = found.count.added === 0;
  return (
    <Dialog open={isOpen} onOpenChange={(open) => { if (!open && !isBusy) onCancel(); }}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{isEmpty ? 'There is nothing new to import' : `Import ${dictationsInWords(found.count.added)}?`}</DialogTitle>
          <DialogDescription>{[period(found), leftOutInWords(found.count)].filter(Boolean).join(' ')}</DialogDescription>
        </DialogHeader>
        {!isEmpty && found.columns.length > 0 && (
          <div className="space-y-2">
            <p id="found-columns">These columns of the file are used:</p>
            <dl aria-labelledby="found-columns" className="rounded-lg border border-line bg-card px-3 [&>*+*]:border-t">
              {found.columns.map(({ part, name }) => (
                <div key={part} className="flex justify-between gap-4 py-1.5">
                  <dt className="shrink-0 text-ink-muted">{PARTS[part]}</dt>
                  <dd className="selectable min-w-0 truncate" title={name}>{name}</dd>
                </div>
              ))}
            </dl>
          </div>
        )}
        {found.example && (
          <div className="space-y-2">
            <p id="found-example">The last one begins like this:</p>
            <p aria-labelledby="found-example" className="selectable line-clamp-3 rounded-lg border border-line bg-card p-3 [overflow-wrap:anywhere]">{found.example}</p>
          </div>
        )}
        <DialogFooter>
          <Button variant="secondary" disabled={isBusy} onClick={onCancel}>{isEmpty ? 'Close' : 'Cancel'}</Button>
          {!isEmpty && <Button disabled={isBusy} onClick={onAdd}>{isBusy ? 'Importing...' : 'Import'}</Button>}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
