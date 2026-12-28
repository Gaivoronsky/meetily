'use client';

import React from 'react';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { SettingsBlock, SettingsGroup, SettingsRow } from '@/components/ui/settings-group';

const COLLECTED = [
  {
    label: 'A random user ID',
    description: 'Made up on this computer to tell installations apart. It is not connected with your name or an account.',
  },
  {
    label: 'Models',
    description: 'Transcription and summary model and their provider, for example "Parakeet" or "Ollama". Shows which models people prefer.',
  },
  {
    label: 'Meetings in numbers',
    description: 'Length of the recording and of pauses, number of transcript segments and audio chunks. Helps to improve performance.',
  },
  {
    label: 'Types of audio devices',
    description: 'Only "Bluetooth", "Wired" or "Unknown" for the microphone and the system audio, never the names. Helps to improve compatibility.',
  },
  {
    label: 'Use of the app',
    description: 'Starts and stops, length of a session, used features such as "settings changed", and errors. Helps to fix problems.',
  },
  {
    label: 'Platform',
    description: 'Operating system, version of the app and architecture, for example "macOS" and "aarch64". Shows what to support.',
  },
];

const NEVER_COLLECTED = [
  'Meeting names or titles',
  'File names, file paths or meeting folders',
  'Transcripts or other content of meetings',
  'Audio recordings',
  'Names of devices',
  'Personal information or anything that identifies you',
];

const EXAMPLE = `{
  "event": "meeting_ended",
  "app_version": "0.4.1",
  "transcription_provider": "parakeet",
  "transcription_model": "parakeet-tdt-0.6b-v3-int8",
  "summary_provider": "ollama",
  "summary_model": "llama3.2:latest",
  "total_duration_seconds": "125.5",
  "microphone_device_type": "Wired",
  "system_audio_device_type": "Bluetooth",
  "chunks_processed": "150",
  "had_fatal_error": "false"
}`;

interface AnalyticsDataModalProps {
  isOpen: boolean;
  onClose: () => void;
  onConfirmDisable: () => void;
}

export default function AnalyticsDataModal({ isOpen, onClose, onConfirmDisable }: AnalyticsDataModalProps) {

  return (
    <Dialog open={isOpen} onOpenChange={(open) => { if (!open) onClose(); }}>
      <DialogContent className="flex max-h-[min(calc(100vh-48px),560px)] flex-col overflow-hidden">
        <DialogHeader>
          <DialogTitle>Turn off usage analytics?</DialogTitle>
          <DialogDescription>
            Meetily sends this anonymous data while analytics is on.
          </DialogDescription>
        </DialogHeader>

        <div className="-mx-5 -my-3 min-h-0 flex-1 space-y-5 overflow-y-scroll py-3 pl-5 pr-2.5 [mask-image:linear-gradient(transparent,black_12px,black_calc(100%-12px),transparent)]">
          <SettingsGroup title="Collected">
            {COLLECTED.map((item) => <SettingsRow key={item.label} {...item} />)}
          </SettingsGroup>
          <SettingsGroup title="Never collected">
            <SettingsBlock>
              <ul className="list-disc space-y-1 pl-4 text-sm marker:text-ink-muted">
                {NEVER_COLLECTED.map((item) => <li key={item}>{item}</li>)}
              </ul>
            </SettingsBlock>
          </SettingsGroup>
          <SettingsGroup title="Example">
            <SettingsBlock>
              <pre className="selectable overflow-x-auto text-xs text-ink-muted">{EXAMPLE}</pre>
            </SettingsBlock>
          </SettingsGroup>
        </div>

        <DialogFooter>
          <Button variant="secondary" onClick={onClose}>Keep analytics on</Button>
          <Button onClick={onConfirmDisable}>Turn off analytics</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
