'use client';

import { useState, useEffect } from 'react';
import { Copy, FileAudio, Globe, RotateCcw } from 'lucide-react';
import { RecordingControls } from '@/components/RecordingControls';
import { RecordingStatusBar } from '@/components/RecordingStatusBar';
import { PermissionWarning } from '@/components/PermissionWarning';
import { useSidebar } from '@/components/Sidebar/SidebarProvider';
import { Button } from '@/components/ui/button';
import { PageHeader } from '@/components/ui/page-header';
import { usePermissionCheck } from '@/hooks/usePermissionCheck';
import { useRecordingState, RecordingStatus } from '@/contexts/RecordingStateContext';
import { useTranscripts } from '@/contexts/TranscriptContext';
import { useConfig } from '@/contexts/ConfigContext';
import { useImportDialog } from '@/contexts/ImportDialogContext';
import Analytics from '@/lib/analytics';
import { HomeSummary } from './_components/HomeSummary';
import { RecentMeetings } from './_components/RecentMeetings';
import { RecordingNotes } from './_components/RecordingNotes';
import { SavingProgress } from './_components/SavingProgress';
import { Dictations } from '@/components/Dictation/Dictations';
import { PermissionCard } from '@/components/Dictation/PermissionCard';
import { SlowConnection } from '@/components/Dictation/SlowConnection';
import { SettingsModals } from './_components/SettingsModal';
import { TranscriptPanel } from './_components/TranscriptPanel';
import { UnsavedTranscript } from './_components/UnsavedTranscript';
import { useMicrophoneName } from './_components/useMicrophoneName';
import { useMeetingCards } from '@/hooks/useMeetingCards';
import { useModalState } from '@/hooks/useModalState';
import { useRecordingStart } from '@/hooks/useRecordingStart';
import { useRecordingStop } from '@/hooks/useRecordingStop';
import { useTranscriptRecovery } from '@/hooks/useTranscriptRecovery';
import { TranscriptRecovery } from '@/components/TranscriptRecovery';
import { indexedDBService } from '@/services/indexedDBService';
import { toast } from 'sonner';
import { useRouter } from 'next/navigation';

/** After a recording has stopped, until its meeting opens */
const SAVING = [RecordingStatus.PROCESSING_TRANSCRIPTS, RecordingStatus.SAVING, RecordingStatus.COMPLETED];

// RecordingStateContext follows the backend, so the hooks below have nothing to report
const ignore = () => {};

function describeSources(hasMicrophone: boolean, hasSystemAudio: boolean): string {
  if (hasMicrophone) return hasSystemAudio ? 'Microphone and system audio' : 'Microphone only: system audio is not available';
  return hasSystemAudio ? 'System audio only: no microphone found' : 'No microphone and no system audio found';
}

export default function Home() {
  const [isRecordingDisabled, setIsRecordingDisabled] = useState(false);
  const [showRecoveryDialog, setShowRecoveryDialog] = useState(false);

  // Use contexts for state management
  const { meetingTitle, transcripts, copyTranscript, clearTranscripts, currentMeetingId } = useTranscripts();
  const { transcriptModelConfig, betaFeatures } = useConfig();
  const { openImportDialog } = useImportDialog();
  const { isRecording, isPaused, isStopping, isProcessing, status, statusMessage, setStatus } = useRecordingState();

  // Hooks
  const { hasMicrophone, hasSystemAudio, isChecking, checkPermissions } = usePermissionCheck();
  const [hasChecked, setHasChecked] = useState(false);
  const { refetchMeetings } = useSidebar();
  const meetingCards = useMeetingCards();
  const microphone = useMicrophoneName();
  const { modals, showModal, hideModal } = useModalState(transcriptModelConfig);
  const { handleRecordingStart, isAutoStarting } = useRecordingStart(isRecording, ignore, showModal);

  // Get handleRecordingStop function and setIsStopping (state comes from global context)
  const { handleRecordingStop, setIsStopping } = useRecordingStop(ignore, setIsRecordingDisabled);

  // Recovery hook
  const {
    recoverableMeetings,
    checkForRecoverableTranscripts,
    recoverMeeting,
    loadMeetingTranscripts,
    deleteRecoverableMeeting
  } = useTranscriptRecovery();

  const router = useRouter();

  // The warning stays while the devices are checked again
  useEffect(() => {
    if (!isChecking) setHasChecked(true);
  }, [isChecking]);

  useEffect(() => {
    // Track page view
    Analytics.trackPageView('home');
  }, []);

  // Startup recovery check
  useEffect(() => {
    const performStartupChecks = async () => {
      try {
        // A recording that goes on or is being saved is not an interrupted one
        if (isRecording ||
          status === RecordingStatus.STOPPING ||
          status === RecordingStatus.PROCESSING_TRANSCRIPTS ||
          status === RecordingStatus.SAVING) {
          return;
        }

        // 1. Clean up old meetings (7+ days)
        try {
          await indexedDBService.deleteOldMeetings(7);
        } catch (error) {
          console.warn('⚠️ Failed to clean up old meetings:', error);
        }

        // 2. Clean up saved meetings (24+ hours after save)
        try {
          await indexedDBService.deleteSavedMeetings(24);
        } catch (error) {
          console.warn('⚠️ Failed to clean up saved meetings:', error);
        }

        // 3. Always check for recoverable meetings on startup
        // Don't skip based on sessionStorage - we need to check every time
        await checkForRecoverableTranscripts();
      } catch (error) {
        console.error('Failed to perform startup checks:', error);
      }
    };

    performStartupChecks();
  }, [checkForRecoverableTranscripts, isRecording, status]);

  // Watch for recoverable meetings changes and show dialog once per session
  useEffect(() => {
    // Only show dialog if we have meetings and haven't shown it yet this session
    if (recoverableMeetings.length > 0) {
      const shownThisSession = sessionStorage.getItem('recovery_dialog_shown');
      if (!shownThisSession) {
        setShowRecoveryDialog(true);
        sessionStorage.setItem('recovery_dialog_shown', 'true');
      }
    }
  }, [recoverableMeetings]);

  const isSaving = SAVING.includes(status);
  const isLive = isRecording || isStopping || isSaving;

  // After a reload the current recording looks interrupted until its state is known
  useEffect(() => {
    if (isLive) setShowRecoveryDialog(false);
  }, [isLive]);

  // Handle recovery with toast notifications and navigation
  const handleRecovery = async (meetingId: string) => {
    try {
      const result = await recoverMeeting(meetingId);

      if (result.success) {
        // It was the last recording, which Home shows as not saved
        if (meetingId === currentMeetingId) {
          clearTranscripts();
          setStatus(RecordingStatus.IDLE);
        }
        const recoveredMessage = toast.success(result.wasSaved ? 'This recording was saved already' : 'Meeting recovered', {
          description: result.wasSaved ? undefined : result.audioRecoveryStatus?.status === 'success'
            ? 'Transcripts and audio recovered'
            : 'Transcripts recovered (no audio available)',
          action: result.meetingId ? {
            label: 'View meeting',
            onClick: () => {
              router.push(`/meeting-details?id=${result.meetingId}`);
            }
          } : undefined,
          duration: 10000,
        });

        // Refresh sidebar to show the newly recovered meeting
        await refetchMeetings();

        // If no more recoverable meetings, clear session flag so dialog can show again
        if (recoverableMeetings.length === 0) {
          sessionStorage.removeItem('recovery_dialog_shown');
        }

        // Auto-navigate after a short delay
        if (result.meetingId) {
          setTimeout(() => {
            router.push(`/meeting-details?id=${result.meetingId}`);
            // It offers to open the meeting that is open now
            toast.dismiss(recoveredMessage);
          }, 2000);
        }
      }
    } catch (error) {
      toast.error('Failed to recover meeting', {
        description: error instanceof Error ? error.message : 'Unknown error occurred',
      });
      throw error;
    }
  };

  // Handle dialog close - clear session flag if no meetings left
  const handleDialogClose = () => {
    setShowRecoveryDialog(false);
    // If user closes dialog and there are no more meetings, clear the flag
    // This allows the dialog to show again next session if new meetings appear
    if (recoverableMeetings.length === 0) {
      sessionStorage.removeItem('recovery_dialog_shown');
    }
  };

  const hasLanguages = ['localWhisper', 'tinyasr', 'cohere'].includes(transcriptModelConfig.provider);

  return (
    <div className="flex h-full flex-col">
      <SettingsModals modals={modals} onClose={hideModal} />
      <TranscriptRecovery
        isOpen={showRecoveryDialog && !isLive}
        onClose={handleDialogClose}
        recoverableMeetings={recoverableMeetings}
        onRecover={handleRecovery}
        onDelete={deleteRecoverableMeeting}
        onLoadPreview={loadMeetingTranscripts}
      />

      <PageHeader title={isLive ? <span title={meetingTitle}>{meetingTitle}</span> : 'Home'}>
        {isRecording && !isStopping && <RecordingStatusBar isPaused={isPaused} />}
        {isLive && transcripts.length > 0 && (
          <Button variant="glass" size="icon" onClick={copyTranscript} title="Copy transcript"><Copy /></Button>
        )}
        {isLive && hasLanguages && (
          <Button variant="glass" size="icon" onClick={() => showModal('languageSettings')} title="Language"><Globe /></Button>
        )}
      </PageHeader>

      {/* RecordingControls has the same place in both layouts, so that it keeps its state and listeners
          when a recording starts */}
      <div className={isLive ? 'min-h-0 flex-1' : 'min-h-0 flex-1 overflow-y-scroll px-5 pb-6 pt-3'}>
        {/* 10 px on the right are the scroll bar of the text, so that the recorder is in the middle of the column */}
        <div className={isLive ? 'flex h-full flex-col pb-4 pr-2.5' : 'mx-auto max-w-[720px] space-y-1'}>
          {isLive ? (
            <div className="-mr-2.5 min-h-0 flex-1 [mask-image:linear-gradient(transparent,black_16px,black_calc(100%-24px),transparent)]">
              <TranscriptPanel isProcessing={isProcessing} isStopping={isStopping} isLive />
            </div>
          ) : (
            <HomeSummary
              cards={meetingCards.cards}
              hasMicrophone={!hasChecked || hasMicrophone}
              onLanguage={() => showModal('languageSettings')}
            />
          )}

          {isLive && !isSaving && <RecordingNotes />}
          {isSaving ? <SavingProgress status={status} /> : (
            <RecordingControls
              isRecording={isRecording}
              onRecordingStop={(callApi = true) => handleRecordingStop(callApi)}
              onRecordingStart={handleRecordingStart}
              onStopInitiated={() => setIsStopping(true)}
              isRecordingDisabled={isRecordingDisabled || (hasChecked && !hasMicrophone && !hasSystemAudio)}
              isAutoStarting={isAutoStarting}
              sources={hasChecked ? describeSources(hasMicrophone, hasSystemAudio) : undefined}
              microphone={microphone}
              error={status === RecordingStatus.ERROR ? statusMessage : undefined}
              onDismissError={() => setStatus(RecordingStatus.IDLE)}
            >
              {betaFeatures.importAndRetranscribe && (
                <Button variant="secondary" onClick={() => openImportDialog()}><FileAudio /> Import audio</Button>
              )}
            </RecordingControls>
          )}

          {!isLive && (
            <div className="space-y-6 pt-5">
              {hasChecked && (
                <PermissionWarning
                  hasMicrophone={hasMicrophone}
                  hasSystemAudio={hasSystemAudio}
                  onRecheck={checkPermissions}
                  isRechecking={isChecking}
                />
              )}
              {recoverableMeetings.length > 0 && (
                <div className="flex items-center gap-4 rounded-card border border-line bg-card px-4 py-3">
                  <RotateCcw className="size-4 shrink-0 text-warn-ink" />
                  <p className="flex-1">
                    {recoverableMeetings.length === 1
                      ? 'One recording was interrupted and can be recovered.'
                      : `${recoverableMeetings.length} recordings were interrupted and can be recovered.`}
                  </p>
                  <Button variant="secondary" onClick={() => setShowRecoveryDialog(true)}>Review</Button>
                </div>
              )}
              <UnsavedTranscript />
              <PermissionCard />
              <SlowConnection />
              <RecentMeetings {...meetingCards} />
              <Dictations />
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
