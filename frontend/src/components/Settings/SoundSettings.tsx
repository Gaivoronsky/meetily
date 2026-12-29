import React from 'react';
import { AudioBackendSelector } from '@/components/AudioBackendSelector';
import { MicrophoneSettings } from '@/components/Dictation/MicrophoneSettings';
import { DictationNotLoaded } from '@/components/Settings/DictationNotLoaded';
import { DictationSound } from '@/components/Settings/DictationSound';
import { RecordingDevices } from '@/components/Settings/RecordingDevices';
import { useDictation } from '@/contexts/DictationContext';
import { useRecordingState } from '@/contexts/RecordingStateContext';

/** What Meetily hears, and what is heard of it */
export function SoundSettings() {
  const { overview, changeSettings } = useDictation();
  const { isRecording } = useRecordingState();
  return (
    <div className="space-y-6">
      <RecordingDevices />
      {!overview ? <DictationNotLoaded /> : overview.supported && (
        <>
          <MicrophoneSettings settings={overview.settings} onChange={changeSettings} />
          <DictationSound settings={overview.settings} onChange={changeSettings} />
        </>
      )}
      <AudioBackendSelector disabled={isRecording} />
    </div>
  );
}
