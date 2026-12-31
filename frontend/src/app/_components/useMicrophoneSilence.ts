import { useEffect, useState } from 'react';
import { recordingService } from '@/services/recordingService';

/** The microphone of the recording has sent nothing for 10 seconds, see src-tauri/src/recording_window. Only on macOS. */
export function useMicrophoneSilence(): boolean {
  const [isSilent, setIsSilent] = useState(false);

  useEffect(() => {
    /** The answer is older than that, or nobody waits for it any more */
    let isKnown = false;
    const listening = recordingService.onMicrophoneSilence((silent) => {
      isKnown = true;
      setIsSilent(silent);
    });
    // It can be silent since before this page was opened
    listening.then(() => recordingService.isMicrophoneSilent())
      .then((silent) => { if (!isKnown) setIsSilent(silent); })
      .catch((error) => console.error('Failed to ask whether the microphone is silent:', error));
    return () => {
      isKnown = true;
      void listening.then((stop) => stop());
    };
  }, []);

  return isSilent;
}
