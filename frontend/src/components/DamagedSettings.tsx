import { useEffect } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { toast } from 'sonner';

interface DamagedFile {
  file: string;
  /** Its place now */
  kept_as: string;
  /** Its settings are those from before the last change, not the defaults */
  is_restored: boolean;
}

/** What is in the files, see src-tauri/src/settings_files.rs */
const CONTENTS: Record<string, string> = {
  'recording_preferences.json': 'Recordings: folder, devices and saving of the audio, which is on now',
  'recording-window.json': 'Recording window',
  'call-detection.json': 'Calls, which are off now',
  'calendar.json': 'Calendar, which is off now',
  'claude-access.json': 'What Claude may read, which is nothing now',
  'agents.json': 'Projects whose agents show no card',
  'dictation-vocabulary-changes.json': 'What Claude has changed in the vocabulary, which stays as it is now',
  'notifications.json': 'Notifications',
  'onboarding-status.json': 'The first setup, which starts again',
  'preferences.json': 'Reminder to tell the participants',
  'tasks.json': 'Finding tasks after a summary',
  'updates.json': 'Looking for new versions, which Tandem asks about again',
};

/** Tells once which settings are back to their defaults, or to an earlier state, because their file was damaged. */
export function DamagedSettings() {
  useEffect(() => {
    const tell = async () => {
      try {
        const files = await invoke<DamagedFile[]>('take_damaged_settings');
        if (files.length === 0) return;
        toast.warning(files.every(({ is_restored }) => is_restored) ? 'Some settings may be older now' : 'Some settings are back to their defaults', {
          description: (
            <div className="space-y-1">
              <p>Their files were damaged. Tandem has kept them under other names.</p>
              {files.map(({ file, kept_as, is_restored }) => (
                <p key={kept_as}>
                  {CONTENTS[file] ?? file}{is_restored && ', as before its last change'}: <span className="selectable [overflow-wrap:anywhere]">{kept_as}</span>
                </p>
              ))}
            </div>
          ),
          // The window can be hidden now
          duration: Infinity,
        });
      } catch (error) {
        console.error('Failed to ask for damaged settings:', error);
      }
    };
    // Also those from before this page was there
    const listening = listen('damaged-settings', tell);
    void listening.then(tell);
    return () => { void listening.then((stop) => stop()); };
  }, []);
  return null;
}
