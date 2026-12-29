import React from 'react';
import { invoke } from '@tauri-apps/api/core';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { SettingsRow } from '@/components/ui/settings-group';

interface FolderRowProps {
  label: string;
  path: string;
  /** What the folder is for */
  note?: string;
  onOpen: () => void;
  onChange?: () => void;
}

export function FolderRow({ label, path, note, onOpen, onChange }: FolderRowProps) {
  return (
    <SettingsRow label={label} description={<>{note && <p>{note}</p>}<span className="selectable break-words">{path}</span></>}>
      {onChange && <Button variant="outline" aria-label={`Change: ${label}`} onClick={onChange}>Change...</Button>}
      <Button variant="outline" aria-label={`Open: ${label}`} onClick={onOpen}>Open</Button>
    </SettingsRow>
  );
}

/** Asks for the folder of the next recordings. The new one arrives with the event `recording-preferences-changed`. */
export async function changeRecordingsFolder() {
  try {
    await invoke('select_recording_folder');
  } catch (error) {
    console.error('Failed to change the recordings folder:', error);
    toast.error('The folder was not changed', { description: String(error) });
  }
}
