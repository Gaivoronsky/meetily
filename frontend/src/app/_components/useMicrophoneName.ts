import { useEffect, useState } from 'react';
import { useConfig } from '@/contexts/ConfigContext';
import { useRecordingState } from '@/contexts/RecordingStateContext';
import { usePreferredMicrophone } from '@/hooks/usePreferredMicrophone';
import { cachedDeviceLabel } from '@/lib/audioDevices';
import { recordingService } from '@/services/recordingService';

/** The microphone that records: the chosen one, unless the backend had to take another. */
export function useMicrophoneName(): string {
  const { micDevice } = useConfig().selectedDevices;
  const { isRecording } = useRecordingState();
  const preferred = usePreferredMicrophone();
  const [replacement, setReplacement] = useState<string | null>(null);

  useEffect(() => {
    const listening = [
      recordingService.onMicDeviceSwitched(({ device_name, device_label }) => (
        setReplacement(device_label || cachedDeviceLabel(device_name))
      )),
      recordingService.onMicUnavailable(() => setReplacement('No microphone, only system audio')),
    ];
    return () => listening.forEach((listener) => void listener.then((stop) => stop()));
  }, []);

  // It can come before the recording has started, so it is forgotten only after the end
  useEffect(() => {
    if (!isRecording) return;
    return () => setReplacement(null);
  }, [isRecording]);

  return replacement ?? (micDevice ? cachedDeviceLabel(micDevice) : preferred ?? 'Default microphone');
}
