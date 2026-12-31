import React from 'react';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';

interface ConfirmationModalProps {
  onConfirm: () => void;
  onCancel: () => void;
  text: string;
  isOpen: boolean;
  /** An answer is still on its way */
  isBusy?: boolean;
  /** When it has faded out. `preventDefault` if the focus does not go back to where it was */
  onCloseAutoFocus?: (event: Event) => void;
  title?: string;
  /** Name of the red button */
  action?: string;
}

export function ConfirmationModal({ onConfirm, onCancel, text, isOpen, isBusy, onCloseAutoFocus, title = 'Confirm deletion', action = 'Delete' }: ConfirmationModalProps) {
  return (
    <Dialog open={isOpen} onOpenChange={(open) => { if (!open) onCancel(); }}>
      <DialogContent className="max-w-sm" onCloseAutoFocus={onCloseAutoFocus}>
        <DialogHeader>
          <DialogTitle>{title}</DialogTitle>
          <DialogDescription>{text}</DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <Button variant="secondary" onClick={onCancel}>Cancel</Button>
          <Button variant="destructive" disabled={isBusy} onClick={onConfirm}>{action}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
