import React, { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { toast } from 'sonner';
import type { ClaudeChange, DictationModes, DictationSettings, VocabularyEntry } from '@/lib/dictation';

export interface DictationOverview {
  /** There is dictation only on macOS */
  supported: boolean;
  /** macOS lets Meetily insert text */
  trusted: boolean;
  /** macOS lets Meetily take pictures of the screen */
  sees_screen: boolean;
  settings: DictationSettings;
  modes: DictationModes;
  vocabulary: VocabularyEntry[];
  /** What Claude has changed in it, until the user has looked at it. The newest comes first */
  claude_changes?: ClaudeChange[];
}

type Change = Partial<Pick<DictationOverview, 'settings' | 'modes' | 'vocabulary'>>;

interface DictationContextType {
  /** Null until it is loaded */
  overview: DictationOverview | null;
  error: string | null;
  reload: () => Promise<void>;
  changeSettings: (choice: Partial<DictationSettings>) => void;
  /** Tells whether it was saved. The user has seen a message if not. */
  changeModes: (change: (modes: DictationModes) => DictationModes) => Promise<boolean>;
  changeVocabulary: (change: (entries: VocabularyEntry[]) => VocabularyEntry[]) => void;
}

export const DictationContext = createContext<DictationContextType | null>(null);

export function useDictation(): DictationContextType {
  const context = useContext(DictationContext);
  if (!context) throw new Error('useDictation must be used within a DictationProvider');
  return context;
}

/** Settings, modes and vocabulary of dictation, see src-tauri/src/dictation. The menu bar and the window change them too. */
export function DictationProvider({ children }: { children: React.ReactNode }) {
  const [overview, setOverview] = useState<DictationOverview | null>(null);
  const [error, setError] = useState<string | null>(null);
  const latest = useRef<DictationOverview | null>(null);
  const lastSave = useRef<Promise<void>>(Promise.resolve());

  const show = useCallback((next: DictationOverview) => {
    latest.current = next;
    setOverview(next);
  }, []);

  const reload = useCallback(async () => {
    const save = lastSave.current;
    await save;
    try {
      const stored = await invoke<DictationOverview>('get_dictation_overview');
      // A newer change is being saved and loads it again
      if (lastSave.current !== save) return;
      show(stored);
      setError(null);
    } catch (error) {
      console.error('Failed to load dictation:', error);
      setError(String(error));
    }
  }, [show]);

  useEffect(() => {
    void reload();
    const listening = listen('dictation-changed', () => reload());
    // The user may come back from the system settings
    const onFocus = () => { void reload(); };
    window.addEventListener('focus', onFocus);
    return () => {
      window.removeEventListener('focus', onFocus);
      void listening.then((stop) => stop());
    };
  }, [reload]);

  /** Shown at once and saved one after another */
  const change = useCallback((command: string, part: Change): Promise<boolean> => {
    if (!latest.current) return Promise.resolve(false);
    show({ ...latest.current, ...part });
    const saved = lastSave.current.then(async () => {
      try {
        await invoke(command, part);
        return true;
      } catch (error) {
        console.error('Failed to save dictation:', error);
        toast.error('Could not save the change', { description: String(error) });
        return false;
      }
    });
    lastSave.current = saved.then(() => {});
    void reload();
    return saved;
  }, [reload, show]);

  const value = useMemo<DictationContextType>(() => ({
    overview,
    error,
    reload,
    changeSettings: (choice) => {
      if (latest.current) void change('set_dictation_settings', { settings: { ...latest.current.settings, ...choice } });
    },
    changeModes: (update) => (latest.current ? change('set_dictation_modes', { modes: update(latest.current.modes) }) : Promise.resolve(false)),
    changeVocabulary: (update) => {
      if (latest.current) void change('set_dictation_vocabulary', { vocabulary: update(latest.current.vocabulary) });
    },
  }), [overview, error, reload, change]);
  return <DictationContext.Provider value={value}>{children}</DictationContext.Provider>;
}
