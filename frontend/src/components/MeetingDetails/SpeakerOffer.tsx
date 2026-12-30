import React, { useEffect, useState } from 'react';
import { useSearchParams } from 'next/navigation';
import { invoke } from '@tauri-apps/api/core';
import { Users, X } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { useConfig } from '@/contexts/ConfigContext';
import { useSpeakerJob, useSpeakerQueue } from '@/contexts/SpeakerQueueContext';
import { speakerJobFor } from '@/lib/speakerQueue';

/** The user does not want to see it again */
const CLOSED_KEY = 'meetily.speakerOffer.closed';

interface SpeakerOfferProps {
  meetingId: string;
  title: string;
  folderPath?: string | null;
  /** There is enough text, and nobody knows who said it */
  isUseful: boolean;
}

/**
 * Right after a recording "You" and "Others" of the live transcript are gone, see docs/SPEAKERS.md. So this is the moment to
 * offer the speakers, for this meeting or for all that follow.
 */
export function SpeakerOffer({ meetingId, title, folderPath, isUseful }: SpeakerOfferProps) {
  const isNew = useSearchParams().get('source') === 'recording';
  const { identifySpeakersAfterRecording, setIdentifySpeakersAfterRecording, companyAfterRecording, transcriptModelConfig, selectedLanguage } = useConfig();
  const queue = useSpeakerQueue();
  const isWaiting = useSpeakerJob(meetingId) !== null;
  const [isClosed, setIsClosed] = useState(() => localStorage.getItem(CLOSED_KEY) === 'true');
  const [hasSound, setHasSound] = useState(false);
  // It would replace the text that a company has written, and that was paid
  const isWanted = isNew && isUseful && !isClosed && !isWaiting && !identifySpeakersAfterRecording && !companyAfterRecording && !!folderPath;

  useEffect(() => {
    if (!isWanted) return;
    invoke<{ auto_save: boolean }>('get_recording_preferences')
      .then(({ auto_save }) => setHasSound(auto_save))
      .catch((error) => console.error('Failed to load recording preferences:', error));
  }, [isWanted]);

  const job = folderPath ? speakerJobFor({ meetingId, title, folderPath }, transcriptModelConfig, selectedLanguage) : null;
  if (!isWanted || !hasSound || !queue || !job) return null;

  const identify = (always: boolean) => {
    if (always) setIdentifySpeakersAfterRecording(true);
    // Not again for this meeting, also if it fails
    setIsClosed(true);
    queue.add(job);
  };
  const close = () => {
    localStorage.setItem(CLOSED_KEY, 'true');
    setIsClosed(true);
  };

  return (
    <div role="group" aria-label="Identify speakers" className="mx-[var(--transcript-side,20px)] mb-2 flex shrink-0 items-start gap-2 rounded-lg border border-line bg-card px-3 py-2">
      <Users aria-hidden="true" className="mt-0.5 size-3.5 shrink-0 text-ink-muted" />
      <div className="min-w-0 flex-1 space-y-2">
        <div>
          <p className="text-sm">Identify who said what?</p>
          <p className="text-xs text-ink-muted">Transcribes the recording again in the background, on this device. The first use downloads 36 MB.</p>
        </div>
        <div className="flex flex-wrap gap-1.5">
          <Button size="sm" variant="secondary" onClick={() => identify(false)}>In this meeting</Button>
          <Button size="sm" variant="secondary" title="Also in Settings > Recording" onClick={() => identify(true)}>After every recording</Button>
        </div>
      </div>
      <Button variant="ghost" size="icon" className="-mr-1.5 -mt-1 shrink-0" title="Do not offer this again" aria-label="Do not offer this again" onClick={close}><X /></Button>
    </div>
  );
}
