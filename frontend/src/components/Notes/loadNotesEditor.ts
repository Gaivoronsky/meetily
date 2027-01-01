import type { NotesEditor } from './NotesEditor';

let loaded: typeof NotesEditor | null = null;

/** The editor is in a file of its own, so that Home opens without it. It is asked for as soon as a recording begins. */
export async function loadNotesEditor(): Promise<typeof NotesEditor> {
  loaded ??= (await import('./NotesEditor')).NotesEditor;
  return loaded;
}

/** Null until it is there */
export const loadedNotesEditor = () => loaded;
