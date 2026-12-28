import { useEffect, useRef } from 'react';
import { listen } from '@tauri-apps/api/event';
import { useSidebar } from '@/components/Sidebar/SidebarProvider';
import { useSettings } from '@/contexts/SettingsContext';

/** Starts a recording requested from the menu bar or an offer to record a call, on any page. */
export function RecordingRequestListener() {
  const { handleRecordingToggle } = useSidebar();
  const { closeSettings } = useSettings();
  const start = () => {
    // The page behind them shows the recording, or why it did not start
    closeSettings();
    handleRecordingToggle();
  };
  // A ref, so that no request is missed while the handler changes.
  const startRef = useRef(start);
  startRef.current = start;

  useEffect(() => {
    const unlisten = listen('start-recording-requested', () => startRef.current());
    return () => { unlisten.then((stop) => stop()); };
  }, []);

  return null;
}
