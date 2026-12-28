import React from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Accessibility } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { useDictation } from '@/contexts/DictationContext';

/** Without the permission the text is only copied. Disappears when macOS allows it. */
export function PermissionCard() {
  const { overview, reload } = useDictation();
  if (!overview?.supported || overview.trusted) return null;
  const ask = async () => {
    await invoke('ask_for_dictation_permission').catch((error) => console.error('Failed to ask for the permission:', error));
    await reload();
  };
  return (
    <div className="flex items-center gap-4 rounded-card border border-line bg-card px-4 py-3">
      <Accessibility aria-hidden="true" className="size-4 shrink-0 text-warn-ink" />
      <p className="flex-1">
        Allow Meetily in Accessibility, so that it can insert your words where the cursor is. Until then they are copied.
      </p>
      <Button variant="secondary" onClick={ask}>Allow</Button>
    </div>
  );
}
