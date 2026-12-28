import { useEffect, useRef } from 'react';
import { listen } from '@tauri-apps/api/event';
import { useSidebar } from '@/components/Sidebar/SidebarProvider';

/** Starts a recording requested from the menu bar or an offer to record a call, on any page. */
export function RecordingRequestListener() {
  const { handleRecordingToggle } = useSidebar();
  // A ref, so that no request is missed while the handler changes.
  const startRef = useRef(handleRecordingToggle);
  startRef.current = handleRecordingToggle;

  useEffect(() => {
    const unlisten = listen('start-recording-requested', () => startRef.current());
    return () => { unlisten.then((stop) => stop()); };
  }, []);

  return null;
}
