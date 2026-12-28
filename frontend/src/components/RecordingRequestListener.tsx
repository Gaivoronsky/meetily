import { useEffect, useRef } from 'react';
import { useRouter } from 'next/navigation';
import { listen } from '@tauri-apps/api/event';
import { useSidebar } from '@/components/Sidebar/SidebarProvider';
import { useSettings } from '@/contexts/SettingsContext';

/**
 * On any page: starts a recording requested from the menu bar, an offer to record a call or the recording window,
 * and opens the list of meetings for the recording window.
 */
export function RecordingRequestListener() {
  const { handleRecordingToggle } = useSidebar();
  const { closeSettings } = useSettings();
  const router = useRouter();
  const start = () => {
    // The page behind them shows the recording, or why it did not start
    closeSettings();
    handleRecordingToggle();
  };
  const openMeetings = () => {
    closeSettings();
    router.push('/meetings');
  };
  const openDictations = () => {
    closeSettings();
    router.push('/dictations');
  };
  // Refs, so that no request is missed while the handlers change.
  const startRef = useRef(start);
  startRef.current = start;
  const openMeetingsRef = useRef(openMeetings);
  openMeetingsRef.current = openMeetings;
  const openDictationsRef = useRef(openDictations);
  openDictationsRef.current = openDictations;

  useEffect(() => {
    const listening = [
      listen('start-recording-requested', () => startRef.current()),
      listen('open-meetings', () => openMeetingsRef.current()),
      listen('open-dictations', () => openDictationsRef.current()),
    ];
    return () => { listening.forEach((unlisten) => { void unlisten.then((stop) => stop()); }); };
  }, []);

  return null;
}
