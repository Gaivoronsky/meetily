import React from 'react';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { PRESETS, usesModel, type DictationMode } from '@/lib/dictation';

/** What the language model may see in this mode, or null if it is only what was said */
function sees({ context }: DictationMode): string | null {
  const parts = [context.application && 'the application', context.selected_text && 'the selected text', context.copied_text && 'the copied text'].filter(Boolean);
  return parts.length > 0 ? `Besides your words the language model sees ${parts.join(', ').replace(/, ([^,]*)$/, ' and $1')}.` : null;
}

interface ModeFromFileProps {
  /** Rust has checked it, but it is not one of the modes yet */
  mode: DictationMode | null;
  isOpen: boolean;
  onAdd: () => void;
  onCancel: () => void;
}

/** Somebody else has written the instructions of a mode from a file. So they are read before the mode can be used. */
export function ModeFromFile({ mode, isOpen, onAdd, onCancel }: ModeFromFileProps) {
  if (!mode) return null;
  const preset = PRESETS.find(({ id }) => id === mode.preset);
  return (
    <Dialog open={isOpen} onOpenChange={(open) => { if (!open) onCancel(); }}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle className="break-words">Add the mode “{mode.name}”?</DialogTitle>
          <DialogDescription>It has the preset {preset?.name}. {preset?.description}</DialogDescription>
        </DialogHeader>
        {mode.instructions && (
          <div className="space-y-2">
            <p id="mode-file-instructions">The language model will do this with everything that you say in this mode:</p>
            <pre
              tabIndex={0} aria-labelledby="mode-file-instructions"
              className="selectable max-h-60 overflow-y-auto whitespace-pre-wrap break-words rounded-lg border border-line bg-card p-3 font-sans focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
            >
              {mode.instructions}
            </pre>
          </div>
        )}
        <p className="text-ctl text-ink-muted">
          {[usesModel(mode) ? sees(mode) : mode.speakers && 'It tells speakers apart, so no language model changes the text.', 'A file has no models and no shortcut. You choose them in the mode, which opens next.'].filter(Boolean).join(' ')}
        </p>
        <DialogFooter>
          <Button variant="secondary" onClick={onCancel}>Cancel</Button>
          <Button onClick={onAdd}>Add mode</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
