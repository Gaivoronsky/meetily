import React from 'react';
import { Button } from '@/components/ui/button';
import { SettingsRow } from '@/components/ui/settings-group';

interface FolderRowProps {
  label: string;
  path: string;
  onOpen: () => void;
}

export function FolderRow({ label, path, onOpen }: FolderRowProps) {
  return (
    <SettingsRow label={label} description={<span className="selectable break-words">{path}</span>}>
      <Button variant="outline" aria-label={`Open: ${label}`} onClick={onOpen}>Open</Button>
    </SettingsRow>
  );
}
