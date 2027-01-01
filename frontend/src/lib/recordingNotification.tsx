import { invoke } from '@tauri-apps/api/core';
import { toast } from 'sonner';

/** Each recording has its own: a hidden window carries out a dismiss later, when the next recording may run */
let shownId: string | number | undefined;

/** The end of a recording takes the message away */
export function dismissRecordingNotification() {
  if (shownId !== undefined) toast.dismiss(shownId);
  shownId = undefined;
}

const preferences = async () => (await import('@tauri-apps/plugin-store')).Store.load('preferences.json');

/** It comes back in Settings > Recording */
async function stopReminding() {
  try {
    const store = await preferences();
    await store.set('show_recording_notification', false);
    await store.save();
  } catch (error) {
    toast.error('Could not turn off the reminder', { description: String(error) });
  }
}

/** Reminds the user to tell the others, unless they want no reminder. A recording does not fail because of it. */
export async function showRecordingNotification(): Promise<void> {
  try {
    const isWanted = await (await preferences()).get<boolean>('show_recording_notification') ?? true;
    // A recording that was cancelled during its start is over already
    if (!isWanted || !await invoke<boolean>('is_recording')) return;
    shownId = toast.info('Tell the others that you are recording', {
      icon: <span className="size-2 rounded-full bg-danger" />,
      cancel: { label: "Don't remind me", onClick: () => void stopReminding() },
      duration: 10000,
    });
  } catch (error) {
    console.error('Failed to show the reminder:', error);
  }
}
