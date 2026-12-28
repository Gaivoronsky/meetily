import { invoke } from '@tauri-apps/api/core';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import Analytics from '@/lib/analytics';

/** Each recording has its own: a hidden window carries out a dismiss later, when the next recording may run */
let shownId: string | number | undefined;

/** A discarded recording takes the message away */
export function dismissRecordingNotification() {
  if (shownId !== undefined) toast.dismiss(shownId);
  shownId = undefined;
}

/**
 * Shows the recording notification toast with compliance message.
 * Checks user preferences and displays a dismissible toast with:
 * - notice to inform participants
 * - "Don't show again" checkbox
 * - Acknowledgment button
 *
 * @returns Promise<void> - Resolves when notification is shown or skipped
 */
export async function showRecordingNotification(): Promise<void> {
  try {
    const { Store } = await import('@tauri-apps/plugin-store');
    const store = await Store.load('preferences.json');
    const showNotification = await store.get<boolean>('show_recording_notification') ?? true;

    // A recording that was cancelled during its start is over already
    if (showNotification && await invoke<boolean>('is_recording')) {
      let dontShowAgain = false;

      const toastId = toast.info('Recording started', {
        description: (
          <div className="mt-1 space-y-3 text-ink">
            <p>Inform all participants this meeting is being recorded.</p>
            <label className="flex items-center gap-2 text-ctl text-ink-muted">
              <input
                type="checkbox"
                onChange={(e) => {
                  dontShowAgain = e.target.checked;
                }}
                className="size-3.5 accent-brand-bright"
              />
              Don't show this again
            </label>
            <Button
              variant="secondary"
              onClick={async () => {
                if (dontShowAgain) {
                  const { Store } = await import('@tauri-apps/plugin-store');
                  const store = await Store.load('preferences.json');
                  await store.set('show_recording_notification', false);
                  await store.save();
                }
                Analytics.trackButtonClick('recording_notification_acknowledged', 'toast');
                toast.dismiss(toastId);
              }}
            >
              I've notified participants
            </Button>
          </div>
        ),
        duration: 10000,
      });
      shownId = toastId;
    }
  } catch (notificationError) {
    console.error('Failed to show recording notification:', notificationError);
    // Don't fail the recording if notification fails
  }
}
