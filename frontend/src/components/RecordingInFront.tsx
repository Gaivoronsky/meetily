import { useEffect, useState } from 'react';
import { usePathname } from 'next/navigation';
import { invoke } from '@tauri-apps/api/core';
import { useMeetingStage } from '@/contexts/MeetingStageContext';
import { useSettings } from '@/contexts/SettingsContext';
import { HOME } from '@/lib/meetingStage';

/** So long another program has to be in front, or Tandem. Otherwise the recording window would flicker */
const SETTLE_MS = 200;

const isVisible = () => document.visibilityState === 'visible';

function useIsInFront(): boolean {
  const [isInFront, setIsInFront] = useState(false);
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const look = () => setIsInFront(isVisible() && document.hasFocus());
    const lookLater = () => {
      clearTimeout(timer);
      // The timers of a page that cannot be seen are slow, and nobody hides a window for a moment
      if (isVisible()) timer = setTimeout(look, SETTLE_MS);
      else look();
    };
    look();
    window.addEventListener('focus', lookLater);
    window.addEventListener('blur', lookLater);
    document.addEventListener('visibilitychange', lookLater);
    return () => {
      clearTimeout(timer);
      window.removeEventListener('focus', lookLater);
      window.removeEventListener('blur', lookLater);
      document.removeEventListener('visibilitychange', lookLater);
    };
  }, []);
  return isInFront;
}

/** Each call waits for the one before, so that the last one counts */
let lastCall: Promise<void> = Promise.resolve();

function tell(on: boolean) {
  lastCall = lastCall
    .then(() => invoke<void>('set_recording_in_front', { on }))
    .catch((error) => console.error('Failed to tell the recording window what is in front:', error));
}

/**
 * Tells the recording window that this window is in front and shows the recording: it makes room then, see
 * src-tauri/src/recording_window. Home says so without a recording too, or that window would flash at the start of one.
 */
export function RecordingInFront() {
  const isInFront = useIsInFront();
  const { veil } = useMeetingStage();
  const path = usePathname();
  // They lie over the recording, and the style of its window can be chosen there
  const { section } = useSettings();
  const isShown = isInFront && (path === HOME || veil !== null) && section === null;

  useEffect(() => {
    if (!isShown) return;
    tell(true);
    return () => tell(false);
  }, [isShown]);

  return null;
}
