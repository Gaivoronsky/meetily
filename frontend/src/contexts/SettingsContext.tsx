import React, { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react';
import { usePathname } from 'next/navigation';
import { listen } from '@tauri-apps/api/event';

export type SettingsSection =
  | 'general' | 'dictation' | 'recording' | 'transcription' | 'summary' | 'models' | 'claude' | 'beta' | 'about';

interface SettingsContextType {
  /** The open section, or null while the settings are closed */
  section: SettingsSection | null;
  openSettings: (section?: SettingsSection) => void;
  closeSettings: () => void;
}

const SettingsContext = createContext<SettingsContextType | null>(null);

export function useSettings(): SettingsContextType {
  const context = useContext(SettingsContext);
  if (!context) throw new Error('useSettings must be used within a SettingsProvider');
  return context;
}

/** The settings open over any page, so that a recording and the open meeting stay as they are. */
export function SettingsProvider({ children }: { children: React.ReactNode }) {
  const [section, setSection] = useState<SettingsSection | null>(null);
  const openSettings = useCallback((next: SettingsSection = 'general') => setSection(next), []);
  const closeSettings = useCallback(() => setSection(null), []);

  // The menu bar, and the recording window, which asks for its own section
  useEffect(() => {
    const listening = listen<SettingsSection | null>('open-settings', ({ payload }) => openSettings(payload || undefined));
    return () => { void listening.then((stop) => stop()); };
  }, [openSettings]);

  // Another page was opened behind them, for example by "View meeting" in a message.
  // app/settings/page.tsx opens the settings and then goes to the home page.
  const pathname = usePathname();
  const lastPathname = useRef(pathname);
  useEffect(() => {
    const last = lastPathname.current;
    lastPathname.current = pathname;
    if (last !== pathname && last !== '/settings' && pathname !== '/settings') closeSettings();
  }, [pathname, closeSettings]);

  const value = useMemo(() => ({ section, openSettings, closeSettings }), [section, openSettings, closeSettings]);
  return <SettingsContext.Provider value={value}>{children}</SettingsContext.Provider>;
}
