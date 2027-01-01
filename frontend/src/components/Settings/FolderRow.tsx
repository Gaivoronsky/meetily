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
  /** Below the path */
  extra?: React.ReactNode;
  onOpen: () => void;
  onChange?: () => void;
  /** Another button */
  children?: React.ReactNode;
}

export function FolderRow({ label, path, note, extra, onOpen, onChange, children }: FolderRowProps) {
  return (
    <SettingsRow label={label} description={<>{note && <p>{note}</p>}<span className="selectable break-words">{path}</span>{extra && <p>{extra}</p>}</>}>
      {onChange && <Button variant="outline" aria-label={`Change: ${label}`} onClick={onChange}>Change...</Button>}
      {children}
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
    toast.error('Could not change the folder', { description: String(error) });
  }
}
