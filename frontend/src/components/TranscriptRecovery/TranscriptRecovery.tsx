/**
 * TranscriptRecovery Component
 *
 * Modal dialog for recovering interrupted meetings from IndexedDB.
 * Displays recoverable meetings, allows preview, and enables recovery or deletion.
 */

import React, { useState, useEffect, useRef } from 'react';
import { formatDistanceToNow } from 'date-fns';
import { AudioLines, Loader2, VolumeX } from 'lucide-react';
import { toast } from 'sonner';
import { ConfirmationModal } from '@/components/ConfirmationModel/confirmation-modal';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog';
import { Button } from '@/components/ui/button';
import { MeetingMetadata, StoredTranscript } from '@/services/indexedDBService';
import { dayLabel, formatDuration, timeOfDay } from '@/lib/time';
import { cn, errorText } from '@/lib/utils';

interface TranscriptRecoveryProps {
  isOpen: boolean;
  onClose: () => void;
  recoverableMeetings: MeetingMetadata[];
  onRecover: (meetingId: string) => Promise<any>;
  onDelete: (meetingId: string) => Promise<void>;
  onLoadPreview: (meetingId: string) => Promise<StoredTranscript[]>;
}

const PREVIEW_LENGTH = 10;

const count = (value: number, noun: string) => `${value} ${noun}${value === 1 ? '' : 's'}`;

/** The clock if the backend sent a full date, otherwise the time from the start of the recording */
function previewTime({ timestamp, audio_start_time }: StoredTranscript): string {
  const date = new Date(timestamp);
  if (timestamp && !isNaN(date.getTime())) return timeOfDay(date);
  return timestamp && audio_start_time !== undefined ? formatDuration(audio_start_time) : '--:--';
}

/** Whether the sound was saved too */
function AudioState({ meeting, iconOnly = false }: { meeting: MeetingMetadata; iconOnly?: boolean }) {
  const Icon = meeting.folderPath ? AudioLines : VolumeX;
  const text = meeting.folderPath ? 'Audio available' : 'No audio';
  return (
    <span
      title={iconOnly ? text : undefined}
      className={cn('flex shrink-0 items-center gap-1', !meeting.folderPath && 'text-warn-ink')}
    >
      <Icon aria-hidden="true" className="size-3" />
      <span className={cn(iconOnly && 'sr-only')}>{text}</span>
    </span>
  );
}

export function TranscriptRecovery({
  isOpen,
  onClose,
  recoverableMeetings,
  onRecover,
  onDelete,
  onLoadPreview,
}: TranscriptRecoveryProps) {
  const [selectedMeetingId, setSelectedMeetingId] = useState<string | null>(null);
  const [previewTranscripts, setPreviewTranscripts] = useState<StoredTranscript[]>([]);
  const [isLoadingPreview, setIsLoadingPreview] = useState(false);
  const [isRecovering, setIsRecovering] = useState(false);
  const [isDeleting, setIsDeleting] = useState(false);
  const [confirmation, setConfirmation] = useState({ isOpen: false, text: '' });
  const previewedMeetingRef = useRef<string | null>(null);

  // Reset selection when dialog opens
  useEffect(() => {
    if (isOpen) {
      setSelectedMeetingId(null);
      setPreviewTranscripts([]);
    }
  }, [isOpen]);

  // Auto-select first meeting if available
  useEffect(() => {
    if (isOpen && recoverableMeetings.length > 0 && !selectedMeetingId) {
      handleMeetingSelect(recoverableMeetings[0].meetingId);
    }
  }, [isOpen, recoverableMeetings, selectedMeetingId]);

  const handleMeetingSelect = async (meetingId: string) => {
    setSelectedMeetingId(meetingId);
    setIsLoadingPreview(true);
    previewedMeetingRef.current = meetingId;

    let transcripts: StoredTranscript[] = [];
    try {
      transcripts = await onLoadPreview(meetingId);
    } catch (error) {
      console.error('Failed to load preview:', error);
    }
    // A late answer must not show the words of another meeting
    if (previewedMeetingRef.current !== meetingId) return;
    setPreviewTranscripts(transcripts.slice(0, PREVIEW_LENGTH));
    setIsLoadingPreview(false);
  };

  const handleRecover = async () => {
    if (!selectedMeetingId) return;

    setIsRecovering(true);
    try {
      await onRecover(selectedMeetingId);
      onClose();
    } catch (error) {
      // The page has already told the user why. The dialog stays open for another try
      console.error('Recovery failed:', error);
    } finally {
      setIsRecovering(false);
    }
  };

  // The text stays while the question fades out
  const closeConfirmation = () => setConfirmation(({ text }) => ({ isOpen: false, text }));

  const handleDelete = async () => {
    closeConfirmation();
    if (!selectedMeetingId) return;

    setIsDeleting(true);
    try {
      await onDelete(selectedMeetingId);
      setSelectedMeetingId(null);
      setPreviewTranscripts([]);
    } catch (error) {
      console.error('Delete failed:', error);
      toast.error('Could not delete the meeting', { description: errorText(error) });
    } finally {
      setIsDeleting(false);
    }
  };

  const selectedMeeting = recoverableMeetings.find(m => m.meetingId === selectedMeetingId);

  const isBusy = isRecovering || isDeleting;

  return (
    <>
      <Dialog open={isOpen} onOpenChange={onClose}>
        <DialogContent className="flex h-[560px] max-w-[760px] flex-col">
          <DialogHeader>
            <DialogTitle>Recover interrupted meetings</DialogTitle>
            <DialogDescription>
              {recoverableMeetings.length === 0 && 'Recordings that were interrupted and not saved appear here.'}
              {recoverableMeetings.length === 1 && 'A recording was interrupted and not saved. You can save it as a meeting.'}
              {recoverableMeetings.length > 1
                && `${recoverableMeetings.length} recordings were interrupted and not saved. Choose one to save it as a meeting.`}
            </DialogDescription>
          </DialogHeader>

          <div className="flex min-h-0 flex-1 gap-5 pt-2">
            <ul aria-label="Interrupted meetings" className="-m-0.5 w-[230px] shrink-0 space-y-0.5 overflow-y-auto p-0.5">
              {recoverableMeetings.map((meeting) => (
                <li key={meeting.meetingId}>
                  <button
                    type="button"
                    onClick={() => handleMeetingSelect(meeting.meetingId)}
                    aria-current={selectedMeetingId === meeting.meetingId || undefined}
                    className={cn(
                      'w-full rounded-lg px-2.5 py-2 text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring',
                      selectedMeetingId === meeting.meetingId ? 'bg-raised' : 'hover:bg-hover',
                    )}
                  >
                    <span className="block truncate text-sm" title={meeting.title}>{meeting.title}</span>
                    <span className="flex items-center gap-2 text-xs text-ink-muted">
                      <span className="min-w-0 flex-1 truncate">
                        {formatDistanceToNow(new Date(meeting.lastUpdated), { addSuffix: true })}
                        {' · '}
                        {count(meeting.transcriptCount, 'line')}
                      </span>
                      <AudioState meeting={meeting} iconOnly />
                    </span>
                  </button>
                </li>
              ))}
            </ul>

            <div className="flex min-w-0 flex-1 flex-col">
              {selectedMeeting ? (
                <>
                  <h3 className="selectable line-clamp-2 break-words text-sm font-semibold">{selectedMeeting.title}</h3>
                  <div className="mt-0.5 flex flex-wrap gap-x-3 text-xs text-ink-muted">
                    <span>
                      {dayLabel(new Date(selectedMeeting.startTime))} at {timeOfDay(new Date(selectedMeeting.startTime))}
                    </span>
                    <span>{count(selectedMeeting.transcriptCount, 'line')}</span>
                    <AudioState meeting={selectedMeeting} />
                  </div>

                  <div className="mt-3 flex min-h-0 flex-1 flex-col overflow-y-auto rounded-lg border border-line bg-[var(--field)] p-3 text-sm">
                    {isLoadingPreview ? (
                      <p className="m-auto flex items-center gap-2 text-ink-muted">
                        <Loader2 className="size-3.5 animate-spin" /> Loading the transcript...
                      </p>
                    ) : previewTranscripts.length === 0 ? (
                      <p className="m-auto text-ink-muted">
                        {selectedMeeting.transcriptCount > 0
                          ? 'The transcript could not be loaded.'
                          : 'Nothing was transcribed in this recording.'}
                      </p>
                    ) : (
                      <>
                        <ol className="space-y-2.5">
                          {previewTranscripts.map((transcript, index) => (
                            <li key={index} className="flex gap-3">
                              <span className="shrink-0 text-xs tabular-nums leading-[18px] text-ink-muted">
                                {previewTime(transcript)}
                              </span>
                              <span className="selectable min-w-0 break-words">{transcript.text}</span>
                            </li>
                          ))}
                        </ol>
                        {selectedMeeting.transcriptCount > PREVIEW_LENGTH && (
                          <p className="pt-3 text-xs text-ink-muted">
                            and {count(selectedMeeting.transcriptCount - PREVIEW_LENGTH, 'more line')}
                          </p>
                        )}
                      </>
                    )}
                  </div>
                </>
              ) : (
                <p className="m-auto text-sm text-ink-muted">
                  {recoverableMeetings.length === 0 ? 'No interrupted meetings are left.' : 'Choose a meeting to see its transcript.'}
                </p>
              )}
            </div>
          </div>

          <DialogFooter>
            <Button
              variant="ghost"
              className="-ml-3 mr-auto text-danger-ink hover:text-danger-ink"
              onClick={() => setConfirmation({
                isOpen: true,
                text: `"${selectedMeeting?.title}" and its transcript will be deleted. This cannot be undone.`,
              })}
              disabled={!selectedMeeting || isBusy}
            >
              {isDeleting ? <><Loader2 className="animate-spin" /> Deleting...</> : 'Delete'}
            </Button>
            <Button variant="secondary" onClick={onClose} disabled={isBusy}>
              {recoverableMeetings.length === 0 ? 'Close' : 'Not now'}
            </Button>
            <Button onClick={handleRecover} disabled={!selectedMeeting || isBusy}>
              {isRecovering ? <><Loader2 className="animate-spin" /> Recovering...</> : 'Recover'}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
      <ConfirmationModal
        isOpen={confirmation.isOpen}
        text={confirmation.text}
        onConfirm={handleDelete}
        onCancel={closeConfirmation}
      />
    </>
  );
}
