import React, { useEffect, useState, useRef } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { AlertCircle, Check, Loader2, Mic, RotateCw } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { useOnboarding } from '@/contexts/OnboardingContext';
import { usePlatform } from '@/hooks/usePlatform';
import { toast } from 'sonner';
import type { ParakeetDownloadProgressEvent } from '@/lib/parakeet';
import { MainButton, OnboardingContainer } from '../OnboardingContainer';
import { OnboardingRow, ProgressBar } from '../shared';

const PARAKEET_MODEL = 'parakeet-tdt-0.6b-v3-int8';

type DownloadStatus = 'waiting' | 'downloading' | 'completed' | 'cancelled' | 'error';

interface DownloadState {
  status: DownloadStatus;
  progress: number;
  downloadedMb: number;
  totalMb: number;
  speedMbps: number;
  error?: string;
}

export function DownloadProgressStep() {
  const {
    goNext,
    parakeetDownloaded,
    parakeetProgressInfo,
    setParakeetDownloaded,
    startBackgroundDownloads,
    completeOnboarding,
  } = useOnboarding();

  const isMac = usePlatform() === 'macos';

  // The download goes on while the user looks at the steps before this one
  const [parakeetState, setParakeetState] = useState<DownloadState>({
    status: parakeetDownloaded ? 'completed' : 'waiting',
    progress: parakeetDownloaded ? 100 : parakeetProgressInfo.percent,
    downloadedMb: parakeetProgressInfo.downloadedMb,
    totalMb: parakeetProgressInfo.totalMb || 670,
    speedMbps: 0,
  });

  const [isCompleting, setIsCompleting] = useState(false);
  const parakeetDownloadStartedRef = useRef(false);
  const retryingRef = useRef(false);

  // Retry download handler
  const handleRetryDownload = async () => {
    // Prevent multiple simultaneous retries
    if (retryingRef.current) {
      console.log('[DownloadProgressStep] Retry already in progress, ignoring');
      return;
    }

    console.log('[DownloadProgressStep] Retrying Parakeet download');
    retryingRef.current = true;

    // Reset error state
    setParakeetState((prev) => ({
      ...prev,
      status: 'waiting',
      error: undefined,
      progress: 0,
      downloadedMb: 0,
      speedMbps: 0,
    }));

    try {
      await invoke('parakeet_retry_download', { modelName: PARAKEET_MODEL });
      // Progress events will update state
    } catch (error) {
      console.error('[DownloadProgressStep] Retry failed:', error);
      setParakeetState((prev) => ({
        ...prev,
        status: 'error',
        error: error instanceof Error ? error.message : String(error),
      }));

      toast.error('Download retry failed', {
        description: 'Please check your connection and try again.',
      });
    } finally {
      // Allow retry again after 2 seconds
      setTimeout(() => {
        retryingRef.current = false;
      }, 2000);
    }
  };

  // Start the required transcription model immediately. No summary model is downloaded: the user can
  // choose Claude Code on the setup screen, or download a local model in the settings.
  useEffect(() => {
    if (parakeetDownloadStartedRef.current) return;
    parakeetDownloadStartedRef.current = true;

    if (!parakeetDownloaded) {
      setParakeetState((prev) => ({ ...prev, status: 'downloading' }));
    }

    startBackgroundDownloads().catch((error) => {
      console.error('Failed to start Parakeet download:', error);
      if (!parakeetDownloaded) {
        setParakeetState((prev) => ({ ...prev, status: 'error', error: String(error) }));
      }
    });
  }, []);

  // Listen to Parakeet download progress
  useEffect(() => {
    const unlistenProgress = listen<ParakeetDownloadProgressEvent>(
      'parakeet-model-download-progress',
      (event) => {
        const { modelName, progress, downloaded_mb, total_mb, speed_mbps, status } = event.payload;
        if (modelName !== PARAKEET_MODEL) return;

        if (status === 'cancelled') {
          setParakeetState((prev) => ({
            ...prev,
            status: 'cancelled',
            progress: 0,
            downloadedMb: 0,
            speedMbps: 0,
          }));
          setParakeetDownloaded(false);
          return;
        }

        setParakeetState((prev) => ({
          ...prev,
          status: status === 'completed' ? 'completed' : 'downloading',
          progress,
          downloadedMb: downloaded_mb ?? prev.downloadedMb,
          totalMb: total_mb ?? prev.totalMb,
          speedMbps: speed_mbps ?? prev.speedMbps,
        }));

        if (status === 'completed') {
          setParakeetDownloaded(true);
        }
      }
    );

    const unlistenComplete = listen<{ modelName: string }>(
      'parakeet-model-download-complete',
      (event) => {
        if (event.payload.modelName === PARAKEET_MODEL) {
          setParakeetState((prev) => ({ ...prev, status: 'completed', progress: 100 }));
          setParakeetDownloaded(true);
        }
      }
    );

    const unlistenError = listen<{ modelName: string; error: string }>(
      'parakeet-model-download-error',
      (event) => {
        // Back and forth between the steps asks for the download again, while the first one goes on
        const isRunning = event.payload.error.includes('already in progress');
        if (event.payload.modelName === PARAKEET_MODEL && !isRunning) {
          setParakeetState((prev) => ({
            ...prev,
            status: 'error',
            error: event.payload.error,
          }));
        }
      }
    );

    return () => {
      unlistenProgress.then((fn) => fn());
      unlistenComplete.then((fn) => fn());
      unlistenError.then((fn) => fn());
    };
  }, []);

  const handleContinue = async () => {
    // Verify actual model availability (catches state drift)
    try {
      await invoke('parakeet_init');
      const actuallyAvailable = await invoke<boolean>('parakeet_has_available_models');

      if (actuallyAvailable && !parakeetDownloaded) {
        console.log('[DownloadProgressStep] Model available but state not updated');
        setParakeetDownloaded(true);
        setParakeetState((prev) => ({
          ...prev,
          status: 'completed',
          progress: 100,
        }));
      } else if (
        !actuallyAvailable &&
        (parakeetState.status === 'error' || parakeetState.status === 'cancelled')
      ) {
        toast.error('Transcription engine required', {
          description: 'Please retry the download before continuing.',
        });
        return;
      }
    } catch (error) {
      console.warn('[DownloadProgressStep] Failed to verify model:', error);
    }

    // Check if downloads are complete for toast notification
    const downloadsComplete = parakeetState.status === 'completed';

    // Show toast if downloads still in progress
    if (!downloadsComplete) {
      toast.info('Downloads will continue in the background', {
        description: 'You can start using the app. Recording will be available once speech recognition is ready.',
        duration: 5000,
      });
    }

    if (isMac) {
      // macOS: Go to Permissions step (will complete after permissions granted)
      goNext();
    } else {
      // Non-macOS: Complete onboarding immediately (downloads continue in background)
      setIsCompleting(true);
      try {
        await completeOnboarding();

        // Small delay to ensure state is saved before reload
        await new Promise(resolve => setTimeout(resolve, 100));

        window.location.reload();
      } catch (error) {
        console.error('Failed to complete onboarding:', error);
        toast.error('Failed to complete setup', {
          description: 'Please try again.',
        });
        setIsCompleting(false);
      }
    }
  };

  const { status, progress, downloadedMb, totalMb, speedMbps, error } = parakeetState;
  const hasFailed = status === 'error' || status === 'cancelled';

  return (
    <OnboardingContainer
      step={3}
      title="Getting things ready"
      description="You can start as soon as the transcription model is downloaded."
      footer={(
        <MainButton onClick={handleContinue} disabled={!parakeetDownloaded || isCompleting}>
          {isCompleting && <Loader2 className="animate-spin" />}
          Continue
        </MainButton>
      )}
    >
      <OnboardingRow icon={Mic} title="Transcription model" description="Turns speech into text on this computer.">
        <span className="shrink-0 text-sm tabular-nums text-ink-muted">
          {status === 'waiting' && 'Waiting...'}
          {status === 'downloading' && `${Math.round(progress)}%`}
          {status === 'completed' && (
            <span className="flex items-center gap-1.5 font-medium text-brand-ink">
              <Check aria-hidden="true" className="size-4" /> Ready
            </span>
          )}
        </span>
      </OnboardingRow>

      {(status === 'waiting' || status === 'downloading') && (
        <div className="space-y-2">
          <ProgressBar value={progress} label="Download of the transcription model" />
          <div className="flex justify-between text-xs tabular-nums text-ink-muted">
            <span>{downloadedMb.toFixed(0)} of {totalMb.toFixed(0)} MB</span>
            {speedMbps > 0 && <span>{speedMbps.toFixed(1)} MB/s</span>}
          </div>
        </div>
      )}

      {hasFailed && (
        <div role="alert" className="flex items-start gap-3 rounded-xl bg-danger-soft p-3">
          <AlertCircle aria-hidden="true" className="mt-px size-4 shrink-0 text-danger-ink" />
          <div className="min-w-0 flex-1">
            <p className="text-sm font-medium">
              {status === 'cancelled' ? 'The download was cancelled' : 'The download failed'}
            </p>
            {error && <p className="selectable max-h-24 overflow-y-auto break-words text-xs text-ink-muted">{error}</p>}
          </div>
          <Button variant="secondary" className="shrink-0" onClick={handleRetryDownload}>
            <RotateCw /> Try again
          </Button>
        </div>
      )}
    </OnboardingContainer>
  );
}
