import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { toast } from 'sonner';
import { useConfig } from '@/contexts/ConfigContext';

export interface RecordingPreferences {
  device_selection_version: [number, number];
  save_folder: string;
  auto_save: boolean;
  file_format: string;
  preferred_mic_device: string | null;
  preferred_system_device: string | null;
  keep_screen_on: boolean;
  tell_others_apart: boolean;
  /** On until the user switches it off */
  recognize_people: boolean;
}

/** All of them are saved together, but several sections show them. So the next section waits for the last choice of the one before. */
let lastSave: Promise<void> = Promise.resolve();

export function useRecordingPreferences() {
  /** Null until they are loaded */
  const [preferences, setPreferences] = useState<RecordingPreferences | null>(null);
  const [error, setError] = useState<string | null>(null);
  const { setSelectedDevices } = useConfig();

  const loadPreferences = useCallback(async () => {
    const save = lastSave;
    await save;
    try {
      const stored = await invoke<RecordingPreferences>('get_recording_preferences');
      // A newer choice is being saved and loads them again
      if (lastSave !== save) return;
      setPreferences(stored);
      setError(null);
    } catch (error) {
      console.error('Failed to load recording preferences:', error);
      setError(String(error));
    }
  }, []);
  useEffect(() => {
    void loadPreferences();
    // The menu bar changes the microphone too
    const listening = listen('recording-preferences-changed', () => loadPreferences());
    return () => { void listening.then((stop) => stop()); };
  }, [loadPreferences]);

  // Choices are saved one after another. The controls are not disabled meanwhile: they would lose the keyboard focus.
  const savePreferences = (prefs: RecordingPreferences) => {
    setPreferences(prefs);
    const save = lastSave.then(async () => {
      try {
        await invoke('set_recording_preferences', { preferences: prefs });
      } catch (error) {
        console.error('Failed to save recording preferences:', error);
        toast.error('Could not save the recording settings', { description: String(error) });
      }
      // Also after a failure: the controls show what is stored
      try {
        const saved = await invoke<RecordingPreferences>('get_recording_preferences');
        // A newer choice contains this one and is saved next
        if (lastSave !== save) return;
        setPreferences(saved);
        setSelectedDevices({ micDevice: saved.preferred_mic_device, systemDevice: saved.preferred_system_device });
      } catch (error) {
        console.error('Failed to reload recording preferences:', error);
      }
    });
    lastSave = save;
    return save;
  };

  return { preferences, error, loadPreferences, savePreferences };
}
