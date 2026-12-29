import React, { useState, useEffect, useRef, useMemo } from 'react';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '../ui/dialog';
import { Button } from '../ui/button';
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '../ui/select';
import { SettingsGroup, SettingsRow } from '../ui/settings-group';
import { Switch } from '../ui/switch';
import { JobError, JobProgress } from '../shared/JobState';
import { LanguageRow, ModelRow } from '../shared/TranscriptionOptions';
import { invoke } from '@tauri-apps/api/core';
import { listen, UnlistenFn } from '@tauri-apps/api/event';
import { toast } from 'sonner';
import { useConfig } from '@/contexts/ConfigContext';
import { languageForModel } from '@/lib/tinyasr';
import { cn } from '@/lib/utils';
import { useTranscriptionModels, ModelOption } from '@/hooks/useTranscriptionModels';
import Analytics from '@/lib/analytics';

interface RetranscribeDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  meetingId: string;
  meetingFolderPath: string | null;
  /** Whether speaker identification is selected when the dialog opens */
  withSpeakers?: boolean;
  onComplete?: () => void;
}

const SPEAKER_COUNTS = [2, 3, 4, 5, 6, 7, 8, 9, 10];

interface RetranscriptionProgress {
  meeting_id: string;
  stage: string;
  progress_percentage: number;
  message: string;
}

interface RetranscriptionResult {
  meeting_id: string;
  segments_count: number;
  duration_seconds: number;
  language: string | null;
}

interface RetranscriptionError {
  meeting_id: string;
  error: string;
}

export function RetranscribeDialog({
  open,
  onOpenChange,
  meetingId,
  meetingFolderPath,
  withSpeakers = false,
  onComplete,
}: RetranscribeDialogProps) {
  const { selectedLanguage, transcriptModelConfig } = useConfig();
  const [isProcessing, setIsProcessing] = useState(false);
  const [progress, setProgress] = useState<RetranscriptionProgress | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [selectedLang, setSelectedLang] = useState(selectedLanguage || 'auto');
  const [identifySpeakers, setIdentifySpeakers] = useState(withSpeakers);
  const [speakerCount, setSpeakerCount] = useState('auto');
  /** The recording of a call has the microphone and the others apart, see src-tauri/src/audio/tracks.rs */
  const [isCall, setIsCall] = useState(false);
  const [isUserAlone, setIsUserAlone] = useState(true);

  // Use centralized model fetching hook
  const {
    availableModels,
    selectedModelKey,
    setSelectedModelKey,
    loadingModels,
    fetchModels,
    resetSelection,
  } = useTranscriptionModels(transcriptModelConfig);

  // Stable refs for callbacks to avoid listener re-registration
  const onCompleteRef = useRef(onComplete);
  const onOpenChangeRef = useRef(onOpenChange);
  useEffect(() => { onCompleteRef.current = onComplete; }, [onComplete]);
  useEffect(() => { onOpenChangeRef.current = onOpenChange; }, [onOpenChange]);

  // Track previous open state to only reset on closed→open transition
  const prevOpenRef = useRef(false);

  // Helper to get selected model details (memoized)
  const selectedModelDetails = useMemo((): ModelOption | undefined => {
    if (!selectedModelKey) return undefined;
    const colonIndex = selectedModelKey.indexOf(':');
    if (colonIndex === -1) return undefined;
    const provider = selectedModelKey.slice(0, colonIndex);
    const name = selectedModelKey.slice(colonIndex + 1);
    return availableModels.find(m => m.provider === provider && m.name === name);
  }, [selectedModelKey, availableModels]);
  const isParakeetModel = selectedModelDetails?.provider === 'parakeet';

  useEffect(() => {
    const usableLang = languageForModel(selectedLang, selectedModelDetails);
    if (usableLang !== selectedLang) setSelectedLang(usableLang);
  }, [selectedModelDetails, selectedLang]);

  // Reset state only when dialog transitions from closed to open
  // This prevents re-initialization when config changes while dialog is already open
  useEffect(() => {
    const wasOpen = prevOpenRef.current;
    prevOpenRef.current = open;

    if (open && !wasOpen) {
      resetSelection();
      setIsProcessing(false);
      setProgress(null);
      setError(null);
      setSelectedLang(selectedLanguage || 'auto');
      setIdentifySpeakers(withSpeakers);
      setSpeakerCount('auto');
      setIsUserAlone(true);

      // Fetch available models using centralized hook
      fetchModels();
    }
  }, [open, withSpeakers, selectedLanguage, transcriptModelConfig, fetchModels]);

  useEffect(() => {
    setIsCall(false);
    if (!open || !meetingFolderPath) return;
    let isCurrent = true;
    invoke<boolean>('has_separate_tracks', { meetingFolderPath })
      .then((has) => { if (isCurrent) setIsCall(has); })
      .catch((err) => console.error('Failed to look at the recording:', err));
    return () => { isCurrent = false; };
  }, [open, meetingFolderPath]);

  // Listen for retranscription events
  useEffect(() => {
    if (!open) return;

    const unlisteners: UnlistenFn[] = [];
    const cleanedUpRef = { current: false };

    const setupListeners = async () => {
      // Progress events
      const unlistenProgress = await listen<RetranscriptionProgress>(
        'retranscription-progress',
        (event) => {
          if (event.payload.meeting_id === meetingId) {
            setProgress(event.payload);
          }
        }
      );
      if (cleanedUpRef.current) {
        unlistenProgress();
        return;
      }
      unlisteners.push(unlistenProgress);

      // Completion event
      const unlistenComplete = await listen<RetranscriptionResult>(
        'retranscription-complete',
        async (event) => {
          if (event.payload.meeting_id === meetingId) {
            await Analytics.track('enhance_transcript_completed', {
              success: 'true',
              duration_seconds: event.payload.duration_seconds.toString(),
              segments_count: event.payload.segments_count.toString()
            });

            setIsProcessing(false);
            toast.success('The new transcript is ready');
            onCompleteRef.current?.();
            onOpenChangeRef.current(false);
          }
        }
      );
      if (cleanedUpRef.current) {
        unlistenComplete();
        unlisteners.forEach(u => u());
        return;
      }
      unlisteners.push(unlistenComplete);

      // Error event
      const unlistenError = await listen<RetranscriptionError>(
        'retranscription-error',
        async (event) => {
          if (event.payload.meeting_id === meetingId) {
            await Analytics.trackError('enhance_transcript_failed');

            setIsProcessing(false);
            setError(event.payload.error);
          }
        }
      );
      if (cleanedUpRef.current) {
        unlistenError();
        unlisteners.forEach(u => u());
        return;
      }
      unlisteners.push(unlistenError);
    };

    setupListeners();

    return () => {
      cleanedUpRef.current = true;
      unlisteners.forEach((unlisten) => unlisten());
    };
  }, [open, meetingId]);

  const handleStartRetranscription = async () => {
    if (!meetingFolderPath) {
      setError('Meeting folder path not available');
      return;
    }

    setIsProcessing(true);
    setError(null);
    setProgress(null);

    try {
      const languageToSend = isParakeetModel ? null : selectedLang === 'auto' ? null : selectedLang;
      await Analytics.track('enhance_transcript_started', {
        language: isParakeetModel ? 'auto' : (selectedLang === 'auto' ? 'auto' : selectedLang),
        model_provider: selectedModelDetails?.provider || '',
        model_name: selectedModelDetails?.name || ''
      });

      await invoke('start_retranscription_command', {
        meetingId,
        meetingFolderPath,
        language: languageToSend,
        model: selectedModelDetails?.name || null,
        provider: selectedModelDetails?.provider || null,
        identifySpeakers,
        speakerCount: identifySpeakers && speakerCount !== 'auto' ? Number(speakerCount) : null,
        isUserAlone,
      });
    } catch (err: any) {
      setIsProcessing(false);
      const errorMsg = typeof err === 'string' ? err : (err?.message || String(err));
      setError(errorMsg);

      await Analytics.trackError('enhance_transcript_failed');
    }
  };

  const handleCancel = async () => {
    if (isProcessing) {
      try {
        await invoke('cancel_retranscription_command');
        setIsProcessing(false);
        setProgress(null);
        toast.info('Retranscription cancelled');
      } catch (err) {
        console.error('Failed to cancel retranscription:', err);
      }
    }
    onOpenChange(false);
  };

  // Prevent closing during processing
  const handleOpenChange = (newOpen: boolean) => {
    if (!newOpen && isProcessing) {
      return;
    }
    onOpenChange(newOpen);
  };

  const handleEscapeKeyDown = (event: KeyboardEvent) => {
    if (isProcessing) {
      event.preventDefault();
    }
  };

  const handleInteractOutside = (event: Event) => {
    if (isProcessing) {
      event.preventDefault();
    }
  };

  const [heading, description] = isProcessing
    ? [withSpeakers && identifySpeakers ? 'Identifying speakers' : 'Retranscribing', 'Keep Meetily open until the new transcript is ready.']
    : error
      ? ['Retranscription failed', 'Meetily could not transcribe this recording again.']
      : [
          withSpeakers ? 'Identify speakers' : 'Retranscribe',
          'The recording is transcribed again. The current transcript will be replaced. Speakers keep their names where they are recognized again.',
        ];

  return (
    <Dialog open={open} onOpenChange={handleOpenChange}>
      <DialogContent
        // The cross, the last button here, does nothing while the job runs
        className={cn('flex max-w-[540px] flex-col', isProcessing && '[&>button:last-child]:hidden')}
        onEscapeKeyDown={handleEscapeKeyDown}
        onInteractOutside={handleInteractOutside}
      >
        <DialogHeader>
          <DialogTitle>{heading}</DialogTitle>
          <DialogDescription>{description}</DialogDescription>
        </DialogHeader>

        <div className="-mx-5 min-h-0 overflow-y-auto px-5">
          {isProcessing ? (
            <JobProgress progress={progress} />
          ) : error ? (
            <JobError>{error}</JobError>
          ) : (
            <SettingsGroup>
              <SettingsRow
                label="Identify speakers"
                htmlFor="identify-speakers"
                description="Runs on this device. The first use downloads 36 MB."
              >
                <Switch id="identify-speakers" checked={identifySpeakers} onCheckedChange={setIdentifySpeakers} />
              </SettingsRow>
              {identifySpeakers && (
                <SettingsRow label="Number of people" description="Automatic detection is less accurate.">
                  <Select value={speakerCount} onValueChange={setSpeakerCount}>
                    <SelectTrigger className="w-80" aria-label="Number of people">
                      <SelectValue />
                    </SelectTrigger>
                    <SelectContent className="max-h-60">
                      <SelectItem value="auto">Detect automatically</SelectItem>
                      {SPEAKER_COUNTS.map((count) => (
                        <SelectItem key={count} value={String(count)}>{count} people</SelectItem>
                      ))}
                    </SelectContent>
                  </Select>
                </SettingsRow>
              )}
              {identifySpeakers && isCall && (
                <SettingsRow
                  label="I was alone at the microphone"
                  htmlFor="user-alone"
                  description="Then it heard only you. Turn off if others spoke in your room."
                >
                  <Switch id="user-alone" checked={isUserAlone} onCheckedChange={setIsUserAlone} />
                </SettingsRow>
              )}
              <LanguageRow model={selectedModelDetails} value={selectedLang} onChange={setSelectedLang} />
              <ModelRow
                models={availableModels}
                value={selectedModelKey}
                onChange={setSelectedModelKey}
                isLoading={loadingModels}
              />
            </SettingsGroup>
          )}
        </div>

        <DialogFooter>
          {isProcessing ? (
            <Button variant="secondary" onClick={handleCancel}>Cancel</Button>
          ) : error ? (
            <>
              <Button variant="secondary" onClick={() => onOpenChange(false)}>Close</Button>
              <Button
                onClick={() => {
                  setError(null);
                  setProgress(null);
                }}
              >
                Try again
              </Button>
            </>
          ) : (
            <>
              <Button variant="secondary" onClick={() => onOpenChange(false)}>Cancel</Button>
              <Button onClick={handleStartRetranscription} disabled={!meetingFolderPath}>Start</Button>
            </>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
