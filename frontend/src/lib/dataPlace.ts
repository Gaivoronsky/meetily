import { invoke } from '@tauri-apps/api/core';
import { toast } from 'sonner';

/** Where the data is, see src-tauri/src/data_place/commands.rs */
export interface DataPlace {
  path: string;
  is_usual: boolean;
  /** Where the data from before the last change still is */
  former: string | null;
  /** Something else is there, not the same data */
  is_former_other: boolean;
}

export interface DataCount { meetings: number; dictations: number }

/** What a change would do */
export interface DataProposal {
  /** To give it back */
  folder: string;
  to: string;
  from: string;
  is_usual: boolean;
  /** Such as "4.2 GB" */
  size: string;
  /** The copy takes no time and no room */
  is_clone: boolean;
  /** Why other users of this Mac can read the data there: the disk ignores who owns a file, or the folder lets them in */
  open_by: 'disk' | 'folder' | null;
  here: DataCount;
  /** The data that is there already */
  found: DataCount | null;
}

export interface DataPlaceNews {
  is_done: boolean;
  kind: 'copy' | 'use' | 'empty';
  /** Where the data is */
  place: string;
  kept: string | null;
  problem: string | null;
}

const many = (count: number, thing: string) => `${count} ${thing}${count === 1 ? '' : 's'}`;

export const inWords = ({ meetings, dictations }: DataCount) => `${many(meetings, 'meeting')} and ${many(dictations, 'dictation')}`;

/** Selects it in the Finder, which does not show the Library folder by itself */
export async function showFormerData() {
  try {
    await invoke('show_former_data');
  } catch (error) {
    toast.error('Could not show the folder', { description: String(error) });
  }
}
