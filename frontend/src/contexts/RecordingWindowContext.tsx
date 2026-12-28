import React, { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { toast } from 'sonner';

export interface RecordingWindowSettings {
  /** There is a recording window only on macOS */
  supported: boolean;
  style: 'classic' | 'mini' | 'none';
  keep_on_screen: boolean;
  live_text: boolean;
  /** Null if it is turned off. See lib/shortcut.ts */
  shortcut: string | null;
  /** The template of new summaries, on every system */
  template: string;
}

interface RecordingWindowContextType {
  /** Null until they are loaded */
  settings: RecordingWindowSettings | null;
  error: string | null;
  reload: () => Promise<void>;
  change: (choice: Partial<Omit<RecordingWindowSettings, 'supported'>>) => Promise<void>;
}

export const RecordingWindowContext = createContext<RecordingWindowContextType | null>(null);

export function useRecordingWindow(): RecordingWindowContextType {
  const context = useContext(RecordingWindowContext);
  if (!context) throw new Error('useRecordingWindow must be used within a RecordingWindowProvider');
  return context;
}

/** Settings of the recording window, see src-tauri/src/recording_window. The window itself changes them too. */
export function RecordingWindowProvider({ children }: { children: React.ReactNode }) {
  const [settings, setSettings] = useState<RecordingWindowSettings | null>(null);
  const [error, setError] = useState<string | null>(null);
  const lastSave = useRef<Promise<void>>(Promise.resolve());

  const reload = useCallback(async () => {
    const save = lastSave.current;
    await save;
    try {
      const stored = await invoke<RecordingWindowSettings>('get_recording_window_settings');
      // A newer choice is saved now and loads them again
      if (lastSave.current !== save) return;
      setSettings(stored);
      setError(null);
    } catch (error) {
      console.error('Failed to load the recording window settings:', error);
      setError(String(error));
    }
  }, []);

  useEffect(() => {
    void reload();
    const listening = listen('recording-window-settings-changed', () => reload());
    return () => { void listening.then((stop) => stop()); };
  }, [reload]);

  // Choices are saved one after another. The controls show them at once.
  const change = useCallback<RecordingWindowContextType['change']>((choice) => {
    setSettings((shown) => shown && { ...shown, ...choice });
    lastSave.current = lastSave.current.then(async () => {
      try {
        // Only this choice is new: the window may have changed another setting meanwhile
        const { supported: _, ...stored } = await invoke<RecordingWindowSettings>('get_recording_window_settings');
        await invoke('set_recording_window_settings', { settings: { ...stored, ...choice } });
      } catch (error) {
        console.error('Failed to save the recording window settings:', error);
        toast.error('Could not change the setting', { description: String(error) });
      }
    });
    // Also after a failure: the controls show what is stored
    return reload();
  }, [reload]);

  const value = useMemo(() => ({ settings, error, reload, change }), [settings, error, reload, change]);
  return <RecordingWindowContext.Provider value={value}>{children}</RecordingWindowContext.Provider>;
}
