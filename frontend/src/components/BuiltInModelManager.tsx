'use client';

import { useState, useEffect, useRef } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { toast } from 'sonner';
import { ModelList, ModelRow } from '@/components/ModelList';
import { matchOption } from '@/components/SearchSelect';
import { errorText } from '@/lib/utils';
import { formatSummaryModelSizeLabelFromMb } from '@/lib/onboarding-summary-model';
import type { ModelStatus } from '@/lib/whisper';

interface ModelInfo {
  name: string;
  display_name: string;
  status: {
    type: 'not_downloaded' | 'downloading' | 'available' | 'corrupted' | 'error';
    progress?: number;
    /** Set here: the backend forgets a failed download */
    error?: string;
  };
  size_mb: number;
  context_size: number;
  description: string;
  gguf_file: string;
}

interface DownloadProgressInfo {
  downloadedMb: number;
  totalMb: number;
  speedMbps: number;
}

interface BuiltInModelManagerProps {
  selectedModel: string;
  onModelSelect: (model: string) => void;
  /** The choice counts at once, not only when a form is saved. Then nothing is chosen by itself */
  isImmediate?: boolean;
  /** A search for models of all lists */
  query?: string;
}

/** The status as ModelRow shows it */
function rowStatus({ type, progress, error }: ModelInfo['status']): ModelStatus {
  switch (type) {
    case 'available': return 'Available';
    case 'downloading': return { Downloading: { progress: progress ?? 0 } };
    case 'corrupted': return { Corrupted: { file_size: 0, expected_min_size: 0 } };
    case 'error': return { Error: error ?? '' };
    default: return 'Missing';
  }
}

export function BuiltInModelManager({
  selectedModel,
  onModelSelect,
  isImmediate = false,
  query = '',
}: BuiltInModelManagerProps) {
  const [models, setModels] = useState<ModelInfo[]>([]);
  const [isLoading, setIsLoading] = useState<boolean>(true);
  const [error, setError] = useState<string | null>(null);
  const [downloadProgress, setDownloadProgress] = useState<Record<string, number>>({});
  const [downloadProgressInfo, setDownloadProgressInfo] = useState<Record<string, DownloadProgressInfo>>({});
  const [downloadingModels, setDownloadingModels] = useState<Set<string>>(new Set());

  // The listener is registered once and reads the latest choice from here
  const selectedModelRef = useRef(selectedModel);
  useEffect(() => {
    selectedModelRef.current = selectedModel;
  }, [selectedModel]);

  /** A ref, because the listener below keeps the first `fetchModels` */
  const hasModels = useRef(false);
  const fetchModels = async () => {
    try {
      setIsLoading(true);
      setError(null);
      // The backend returns them in no fixed order
      const data = ((await invoke('builtin_ai_list_models')) as ModelInfo[]).sort((a, b) => a.size_mb - b.size_mb);
      setModels(data);
      hasModels.current = data.length > 0;

      // If none is selected, take the one that was used last, or the first available
      if (!selectedModelRef.current && !isImmediate) {
        const available = data.filter((m) => m.status.type === 'available');
        const lastUsed = JSON.parse(localStorage.getItem('providerModelMap') || '{}')['builtin-ai'];
        const model = available.find((m) => m.name === lastUsed) ?? available[0];
        if (model) onModelSelect(model.name);
      }
    } catch (error) {
      console.error('Failed to fetch built-in AI models:', error);
      setError(errorText(error));
      // Without any models the list says it
      if (hasModels.current) toast.error('Could not load the models', { description: errorText(error), duration: 10_000 });
    } finally {
      setIsLoading(false);
    }
  };

  useEffect(() => {
    fetchModels();
  }, []);

  // Listen for download progress events
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;

    const setupListener = async () => {
      unlisten = await listen('builtin-ai-download-progress', (event: any) => {
        const { model, progress, downloaded_mb, total_mb, speed_mbps, status, error } = event.payload;

        // Update percentage progress
        setDownloadProgress((prev) => ({
          ...prev,
          [model]: progress,
        }));

        // Update detailed progress info (MB, speed)
        setDownloadProgressInfo((prev) => ({
          ...prev,
          [model]: {
            downloadedMb: downloaded_mb ?? 0,
            totalMb: total_mb ?? 0,
            speedMbps: speed_mbps ?? 0,
          },
        }));

        // Handle downloading status - restore downloadingModels state on modal reopen
        if (status === 'downloading') {
          setDownloadingModels((prev) => {
            if (!prev.has(model)) {
              const newSet = new Set(prev);
              newSet.add(model);
              return newSet;
            }
            return prev;
          });
        }

        // Handle completed status
        if (status === 'completed') {
          setDownloadingModels((prev) => {
            const newSet = new Set(prev);
            newSet.delete(model);
            return newSet;
          });
          // Clean up progress state
          setDownloadProgress((prev) => {
            const { [model]: _, ...rest } = prev;
            return rest;
          });
          setDownloadProgressInfo((prev) => {
            const { [model]: _, ...rest } = prev;
            return rest;
          });
          // Refresh models list
          fetchModels();
        }

        // Handle cancelled status
        if (status === 'cancelled') {
          setDownloadingModels((prev) => {
            const newSet = new Set(prev);
            newSet.delete(model);
            return newSet;
          });
          // Clean up progress state
          setDownloadProgress((prev) => {
            const { [model]: _, ...rest } = prev;
            return rest;
          });
          setDownloadProgressInfo((prev) => {
            const { [model]: _, ...rest } = prev;
            return rest;
          });
          // Refresh models list
          fetchModels();
        }

        // Handle error status
        if (status === 'error') {
          setDownloadingModels((prev) => {
            const newSet = new Set(prev);
            newSet.delete(model);
            return newSet;
          });
          // Clean up progress state
          setDownloadProgress((prev) => {
            const { [model]: _, ...rest } = prev;
            return rest;
          });
          setDownloadProgressInfo((prev) => {
            const { [model]: _, ...rest } = prev;
            return rest;
          });

          // Update model status to error locally instead of fetching from backend
          // Backend doesn't persist error status, so fetchModels() would return not_downloaded
          setModels((prevModels) =>
            prevModels.map((m) =>
              m.name === model
                ? {
                    ...m,
                    status: { type: 'error', error },
                  }
                : m
            )
          );

          // Don't show error toast here - DownloadProgressToast already handles it
          // Don't call fetchModels() - it would overwrite error status with not_downloaded
        }
      });
      if (disposed) unlisten();
    };

    setupListener();

    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  const downloadModel = async (modelName: string) => {
    try {
      // Optimistically add to downloadingModels for immediate UI feedback
      setDownloadingModels((prev) => new Set([...prev, modelName]));

      await invoke('builtin_ai_download_model', { modelName });
    } catch (error) {
      console.error('Failed to download model:', error);

      // Check if this is a cancellation error (starts with "CANCELLED:")
      const errorMsg = String(error);
      if (errorMsg.startsWith('CANCELLED:')) {
        // Cancel handler already removed from downloadingModels
        return;
      }

      // The list shows the reason, and DownloadProgressToast tells it if the list is closed
      setDownloadingModels((prev) => {
        const newSet = new Set(prev);
        newSet.delete(modelName);
        return newSet;
      });
      setModels((prevModels) =>
        prevModels.map((m) => (m.name === modelName ? { ...m, status: { type: 'error', error: errorMsg } } : m))
      );
    }
  };

  const cancelDownload = async (modelName: string) => {
    try {
      await invoke('builtin_ai_cancel_download', { modelName });
      setDownloadingModels((prev) => {
        const newSet = new Set(prev);
        newSet.delete(modelName);
        return newSet;
      });
    } catch (error) {
      console.error('Failed to cancel download:', error);
    }
  };

  const deleteModel = async (modelName: string) => {
    try {
      await invoke('builtin_ai_delete_model', { modelName });
      fetchModels();
    } catch (error) {
      console.error('Failed to delete model:', error);
      toast.error('Could not delete the model', { description: errorText(error), duration: 10_000 });
    }
  };

  return (
    <ModelList
      title={isImmediate ? 'Built-in models for summaries' : 'Built-in models'}
      description={models.length > 0
        && `Transcripts longer than ${Math.min(...models.map((model) => model.context_size)) / 1024}K tokens are summarized in parts.`}
      isLoading={isLoading && models.length === 0}
      error={models.length === 0 ? error : null}
      onRetry={fetchModels}
      empty="No models found"
      query={query}
    >
      {models.filter((model) => matchOption(model.display_name || model.name, query, ['Built-in AI', model.name, model.description]) > 0).map((model) => {
        const progress = downloadProgress[model.name];
        const progressInfo = downloadProgressInfo[model.name];
        return (
          <ModelRow
            key={model.name}
            id={`builtin-ai/${model.name}`}
            name={model.display_name || model.name}
            about={model.description}
            size={formatSummaryModelSizeLabelFromMb(model.size_mb)}
            status={downloadingModels.has(model.name)
              ? { Downloading: { progress: progress ?? 0 } }
              : rowStatus(model.status)}
            progressDetails={progressInfo?.totalMb > 0
              ? [
                `${progressInfo.downloadedMb.toFixed(0)} of ${progressInfo.totalMb.toFixed(0)} MiB`,
                progressInfo.speedMbps > 0 && `${progressInfo.speedMbps.toFixed(1)} MiB/s`,
              ].filter(Boolean).join(' · ')
              : undefined}
            isSelected={selectedModel === model.name}
            isDraft={!isImmediate}
            onSelect={() => onModelSelect(model.name)}
            onDownload={() => downloadModel(model.name)}
            onCancel={() => cancelDownload(model.name)}
            // The chosen model stays, unless its file is damaged
            onDelete={selectedModel === model.name && model.status.type === 'available'
              ? undefined
              : () => deleteModel(model.name)}
          />
        );
      })}
    </ModelList>
  );
}
