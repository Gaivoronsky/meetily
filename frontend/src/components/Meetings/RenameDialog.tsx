import React, { useState } from 'react';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';

interface RenameDialogProps {
  title: string;
  /** Closes the dialog if the title was saved */
  onSave: (title: string) => Promise<void>;
  onClose: () => void;
}

export function RenameDialog({ title, onSave, onClose }: RenameDialogProps) {
  const [text, setText] = useState(title);
  const [isSaving, setIsSaving] = useState(false);

  const save = async (event: React.FormEvent) => {
    event.preventDefault();
    if (isSaving) return;
    setIsSaving(true);
    await onSave(text.trim());
    setIsSaving(false);
  };

  return (
    <Dialog open onOpenChange={(open) => { if (!open) onClose(); }}>
      <DialogContent className="max-w-sm" aria-describedby={undefined}>
        <DialogTitle>Rename meeting</DialogTitle>
        <form onSubmit={save} className="space-y-4">
          <Input
            aria-label="Meeting title"
            placeholder="Enter meeting title"
            value={text}
            onChange={(event) => setText(event.target.value)}
            onFocus={(event) => event.target.select()}
            autoFocus
          />
          <DialogFooter>
            <Button type="button" variant="secondary" onClick={onClose}>Cancel</Button>
            <Button type="submit" disabled={isSaving}>Save</Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
