import type { DragEvent } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { toast } from 'sonner';
import { errorText } from '@/lib/utils';

/**
 * Goes on with a drag of the page as one of a Markdown file, which other programs take, see
 * src-tauri/recording-window/Drag.swift. Only macOS can do that.
 */
export async function dragOut(event: Pick<DragEvent, 'preventDefault'>, read: () => Promise<{ title: string; text: string }>) {
  event.preventDefault();
  try {
    await invoke('drag_meeting', await read());
  } catch (error) {
    toast.error('Could not export the meeting', { description: errorText(error), duration: 10_000 });
  }
}

/** Its own file comes over the window of Tandem first, which has no use for it. The folder is that of `drag_meeting`. */
export const isDraggedOut = (paths: string[] = []) => paths.some((path) => path.includes('/tandem-drag/'));
