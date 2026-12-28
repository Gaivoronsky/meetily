'use client';

import React, { useState } from 'react';
import { Copy, Ellipsis, FolderOpen, RefreshCw, Trash2, Users } from 'lucide-react';
import { useMeetingActions } from '@/components/Meetings/useMeetingActions';
import { Button } from '@/components/ui/button';
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { useConfig } from '@/contexts/ConfigContext';
import { useSpeakerJob } from '@/contexts/SpeakerQueueContext';
import Analytics from '@/lib/analytics';
import { RetranscribeDialog } from './RetranscribeDialog';

interface MeetingActionsProps {
  meetingId: string;
  title: string;
  folderPath?: string | null;
  hasTranscript: boolean;
  onCopyTranscript: () => void;
  onOpenFolder: () => Promise<void>;
  onRefetchTranscripts: () => Promise<void>;
}

/** What can be done with the recording and the transcript, in the header of a meeting. */
export function MeetingActions({
  meetingId,
  title,
  folderPath,
  hasTranscript,
  onCopyTranscript,
  onOpenFolder,
  onRefetchTranscripts,
}: MeetingActionsProps) {
  const { betaFeatures } = useConfig();
  const waitsForSpeakers = useSpeakerJob(meetingId) !== null;
  const { startDelete, dialogs } = useMeetingActions();
  const [isRetranscribing, setIsRetranscribing] = useState(false);
  const [withSpeakers, setWithSpeakers] = useState(false);

  const retranscribe = (action: string, identifySpeakers: boolean) => {
    Analytics.trackButtonClick(action, 'meeting_details');
    setWithSpeakers(identifySpeakers);
    setIsRetranscribing(true);
  };

  return (
    <>
      {/* Not modal: a modal menu keeps the page blocked while it opens the dialog */}
      <DropdownMenu modal={false}>
        <DropdownMenuTrigger asChild>
          <Button variant="glass" size="icon" title="More actions" aria-label="More actions"><Ellipsis /></Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end">
          {/* Also next to the transcript, which can be hidden */}
          <DropdownMenuItem disabled={!hasTranscript} onClick={onCopyTranscript}>
            <Copy /> Copy transcript
          </DropdownMenuItem>
          <DropdownMenuItem
            onClick={() => {
              Analytics.trackButtonClick('open_recording_folder', 'meeting_details');
              void onOpenFolder();
            }}
          >
            <FolderOpen /> Open recording folder
          </DropdownMenuItem>
          {betaFeatures.importAndRetranscribe && folderPath && (
            <>
              <DropdownMenuItem disabled={waitsForSpeakers} onClick={() => retranscribe('enhance_transcript', false)}>
                <RefreshCw /> Retranscribe...
              </DropdownMenuItem>
              <DropdownMenuItem disabled={waitsForSpeakers} onClick={() => retranscribe('identify_speakers', true)}>
                <Users /> Identify speakers...
              </DropdownMenuItem>
            </>
          )}
          <DropdownMenuItem
            onClick={() => startDelete({ id: meetingId, title })}
            className="text-danger-ink focus:bg-danger-soft focus:text-danger-ink"
          >
            <Trash2 /> Delete
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>

      {dialogs}
      {betaFeatures.importAndRetranscribe && folderPath && (
        <RetranscribeDialog
          open={isRetranscribing}
          onOpenChange={setIsRetranscribing}
          meetingId={meetingId}
          meetingFolderPath={folderPath}
          withSpeakers={withSpeakers}
          onComplete={onRefetchTranscripts}
        />
      )}
    </>
  );
}
