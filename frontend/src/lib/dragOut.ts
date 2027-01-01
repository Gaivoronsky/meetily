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

/**
 * The files of a drag that come from outside. Tauri tells of every drag over the window, also of text and of a picture of the
 * page, which have no paths. On Linux a link has its address there. The file of `drag_meeting` comes over the window of Tandem
 * first, which has no use for it: that is its folder.
 */
export const filesFromOutside = (paths: string[] = []) => (
  paths.some((path) => path.includes('/tandem-drag/')) ? [] : paths.filter((path) => !/^[a-z][a-z\d+.-]+:\/\//i.test(path))
);
