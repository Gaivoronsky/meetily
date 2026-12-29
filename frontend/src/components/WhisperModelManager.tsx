import React, { useState, useEffect, useRef } from 'react';
import { listen } from '@tauri-apps/api/event';
import { invoke } from '@tauri-apps/api/core';
import { toast } from 'sonner';
import { errorText } from '@/lib/utils';
import { ModelInfo, ModelStatus, WHISPER_MODEL_NAMES, WhisperAPI } from '../lib/whisper';
import { ModelList, ModelRow } from './ModelList';
import { matchOption } from './SearchSelect';
import { Accordion, AccordionContent, AccordionItem, AccordionTrigger } from '@/components/ui/accordion';

interface ModelManagerProps {
  selectedModel?: string;
  onModelSelect?: (modelName: string) => void;
  autoSave?: boolean;
  /** A search for models of all lists */
  query?: string;
  /** A finished download is also a choice, because only the models of this engine are shown */
  choosesDownloads?: boolean;
}

/** The default of the backend, see src-tauri/src/config.rs */
const RECOMMENDED_MODEL = 'large-v3-turbo';

const getDisplayName = (modelName: string): string => WHISPER_MODEL_NAMES[modelName] ?? `Whisper ${modelName}`;

export function ModelManager({
  selectedModel,
  onModelSelect,
  autoSave = false,
  query = '',
  choosesDownloads = true
}: ModelManagerProps) {
  const [models, setModels] = useState<ModelInfo[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [downloadingModels, setDownloadingModels] = useState<Set<string>>(new Set());
  const [cancellingModels, setCancellingModels] = useState<Set<string>>(new Set());

  // Refs for stable callbacks
  const onModelSelectRef = useRef(onModelSelect);
  const autoSaveRef = useRef(autoSave);
  const choosesDownloadsRef = useRef(choosesDownloads);

  // Progress throttle map to prevent rapid updates
  const progressThrottleRef = useRef<Map<string, { progress: number; timestamp: number }>>(new Map());
  const cancellationReconciliationModelsRef = useRef<Set<string>>(new Set());
  const cancellationReconcileTimersRef = useRef<Map<string, ReturnType<typeof setTimeout>>>(new Map());

  // Update refs when props change
  useEffect(() => {
    onModelSelectRef.current = onModelSelect;
    autoSaveRef.current = autoSave;
    choosesDownloadsRef.current = choosesDownloads;
  }, [onModelSelect, autoSave, choosesDownloads]);

  // Load persisted downloading state from localStorage
  const getPersistedDownloadingModels = (): Set<string> => {
    try {
      const saved = localStorage.getItem('downloading-models');
      return saved ? new Set<string>(JSON.parse(saved) as string[]) : new Set<string>();
    } catch {
      return new Set<string>();
    }
  };

  // Persist downloading state to localStorage
  const updateDownloadingModels = (updater: (prev: Set<string>) => Set<string>) => {
    setDownloadingModels(prev => {
      const newSet = updater(prev);
      localStorage.setItem('downloading-models', JSON.stringify(Array.from(newSet)));
      return newSet;
    });
  };

  const clearCancellationReconciliation = (modelName: string) => {
    cancellationReconciliationModelsRef.current.delete(modelName);
    const timer = cancellationReconcileTimersRef.current.get(modelName);
    if (timer !== undefined) {
      clearTimeout(timer);
      cancellationReconcileTimersRef.current.delete(modelName);
    }
    setCancellingModels(prev => {
      const next = new Set(prev);
      next.delete(modelName);
      return next;
    });
  };

  const reconcileCancellation = (modelName: string) => {
    if (cancellationReconciliationModelsRef.current.has(modelName)) return;

    cancellationReconciliationModelsRef.current.add(modelName);
    setCancellingModels(prev => new Set([...prev, modelName]));

    const scheduleNextCheck = () => {
      if (!cancellationReconciliationModelsRef.current.has(modelName)) return;
      const timer = setTimeout(() => {
        cancellationReconcileTimersRef.current.delete(modelName);
        void reconcile();
      }, 1000);
      cancellationReconcileTimersRef.current.set(modelName, timer);
    };

    const reconcile = async () => {
      try {
        const modelList = await WhisperAPI.getAvailableModels();
        if (!cancellationReconciliationModelsRef.current.has(modelName)) return;

        const model = modelList.find(candidate => candidate.name === modelName);

        const isStillDownloading = typeof model?.status === 'object' && 'Downloading' in model.status;
        if (model && !isStillDownloading) {
          clearCancellationReconciliation(modelName);
          updateDownloadingModels(prev => {
            const next = new Set(prev);
            next.delete(modelName);
            return next;
          });
          setModels(modelList);
          progressThrottleRef.current.delete(modelName);
          toast.info(
            model.status === 'Available'
              ? `${getDisplayName(modelName)} download completed before cancellation`
              : `${getDisplayName(modelName)} download cancelled`,
            { duration: 3000 }
          );
          return;
        }
      } catch (err) {
        console.warn('Failed to reconcile pending download cancellation:', err);
      }

      scheduleNextCheck();
    };

    void reconcile();
  };

  const initializeModels = async () => {
    try {
      setLoading(true);
      setError(null);
      await WhisperAPI.init();
      const modelList = await WhisperAPI.getAvailableModels();

      // Apply persisted downloading states
      const persistedDownloading = getPersistedDownloadingModels();
      const modelsWithDownloadState = modelList.map(model => {
        if (persistedDownloading.has(model.name) && model.status !== 'Available') {
          if (typeof model.status === 'object' && 'Corrupted' in model.status) {
            updateDownloadingModels(prev => {
              const newSet = new Set(prev);
              newSet.delete(model.name);
              return newSet;
            });
            return model;
          } else if (model.status === 'Missing') {
            updateDownloadingModels(prev => {
              const newSet = new Set(prev);
              newSet.delete(model.name);
              return newSet;
            });
            return model;
          } else {
            return { ...model, status: { Downloading: { progress: 0 } } as ModelStatus };
          }
        }
        return model;
      });

      setModels(modelsWithDownloadState);
    } catch (err) {
      console.error('Failed to initialize Whisper:', err);
      setError(errorText(err));
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    initializeModels();
  }, []);

  // Set up event listeners for download progress
  useEffect(() => {
    let disposed = false;
    const unlisteners: Array<() => void> = [];

    const setupListeners = async () => {
      // Download progress with throttling
      unlisteners.push(await listen<{ modelName: string; progress: number }>(
        'model-download-progress',
        (event) => {
          const { modelName, progress } = event.payload;
          const now = Date.now();
          const throttleData = progressThrottleRef.current.get(modelName);

          // Throttle: only update if 300ms passed OR progress jumped by 5%+
          const shouldUpdate = !throttleData ||
            now - throttleData.timestamp > 300 ||
            Math.abs(progress - throttleData.progress) >= 5;

          if (shouldUpdate) {
            progressThrottleRef.current.set(modelName, { progress, timestamp: now });

            setModels(prevModels =>
              prevModels.map(model =>
                model.name === modelName
                  ? { ...model, status: { Downloading: { progress } } as ModelStatus }
                  : model
              )
            );
          }
        }
      ));

      // Download complete
      unlisteners.push(await listen<{ modelName: string }>(
        'model-download-complete',
        (event) => {
          const { modelName } = event.payload;

          clearCancellationReconciliation(modelName);

          setModels(prevModels =>
            prevModels.map(model =>
              model.name === modelName
                ? { ...model, status: 'Available' as ModelStatus }
                : model
            )
          );

          updateDownloadingModels(prev => {
            const newSet = new Set(prev);
            newSet.delete(modelName);
            return newSet;
          });

          // Clean up throttle data
          progressThrottleRef.current.delete(modelName);


          // Auto-select after download using stable refs
          if (onModelSelectRef.current && choosesDownloadsRef.current) {
            onModelSelectRef.current(modelName);
            if (autoSaveRef.current) {
              saveModelSelection(modelName);
            }
          }
        }
      ));

      // Download error
      unlisteners.push(await listen<{ modelName: string; error: string }>(
        'model-download-error',
        (event) => {
          const { modelName, error } = event.payload;
          const displayName = getDisplayName(modelName);

          clearCancellationReconciliation(modelName);

          setModels(prevModels =>
            prevModels.map(model =>
              model.name === modelName
                ? { ...model, status: { Error: error } as ModelStatus }
                : model
            )
          );

          updateDownloadingModels(prev => {
            const newSet = new Set(prev);
            newSet.delete(modelName);
            return newSet;
          });

          // Clean up throttle data
          progressThrottleRef.current.delete(modelName);

          toast.error(`Failed to download ${displayName}`, {
            description: error,
            duration: 6000,
            action: {
              label: 'Retry',
              onClick: () => downloadModel(modelName)
            }
          });
        }
      ));

      // Another engine was chosen in the meantime
      if (disposed) unlisteners.forEach((unlisten) => unlisten());
    };

    setupListeners();

    return () => {
      disposed = true;
      unlisteners.forEach((unlisten) => unlisten());
      for (const timer of cancellationReconcileTimersRef.current.values()) {
        clearTimeout(timer);
      }
      cancellationReconcileTimersRef.current.clear();
      cancellationReconciliationModelsRef.current.clear();
    };
  }, []); // Empty dependency array - listeners use refs for stable callbacks

  const saveModelSelection = async (modelName: string) => {
    try {
      await invoke('api_save_transcript_config', {
        provider: 'localWhisper',
        model: modelName,
        apiKey: null
      });
    } catch (error) {
      console.error('Failed to save model selection:', error);
    }
  };

  const cancelDownload = async (modelName: string) => {

    try {
      const outcome = await WhisperAPI.cancelDownload(modelName);
      if (outcome === 'pending') {
        reconcileCancellation(modelName);
        return;
      }

      // A worker can finish between the user's click and the cancellation command
      // acquiring its owner. Reconcile instead of overwriting a valid Available state.
      reconcileCancellation(modelName);
    } catch (err) {
      console.error('Failed to cancel download:', err);
      toast.error('Failed to cancel download', {
        description: errorText(err),
        duration: 4000
      });
    }
  };

  const downloadModel = async (modelName: string) => {
    if (downloadingModels.has(modelName)) return;

    clearCancellationReconciliation(modelName);


    try {
      updateDownloadingModels(prev => new Set([...prev, modelName]));

      setModels(prevModels =>
        prevModels.map(model =>
          model.name === modelName
            ? { ...model, status: { Downloading: { progress: 0 } } as ModelStatus }
            : model
        )
      );


      await WhisperAPI.downloadModel(modelName);
    } catch (err) {
      console.error('Download failed:', err);
      updateDownloadingModels(prev => {
        const newSet = new Set(prev);
        newSet.delete(modelName);
        return newSet;
      });

      const errorMessage = errorText(err);
      setModels(prev =>
        prev.map(model =>
          model.name === modelName ? { ...model, status: { Error: errorMessage } } : model
        )
      );
    }
  };

  const selectModel = async (modelName: string) => {
    if (onModelSelect) {
      onModelSelect(modelName);
    }

    if (autoSave) {
      await saveModelSelection(modelName);
    }

  };

  const deleteModel = async (modelName: string) => {
    const displayName = getDisplayName(modelName);

    try {
      await WhisperAPI.deleteCorruptedModel(modelName);

      // Refresh models list
      const modelList = await WhisperAPI.getAvailableModels();
      setModels(modelList);


      // If deleted model was selected, clear selection
      if (selectedModel === modelName && onModelSelect) {
        onModelSelect('');
      }
    } catch (err) {
      console.error('Failed to delete model:', err);
      toast.error(`Failed to delete ${displayName}`, {
        description: errorText(err),
        duration: 4000
      });
    }
  };

  const row = (model: ModelInfo) => (
    <ModelRow
      key={model.name}
      id={`localWhisper/${model.name}`}
      name={getDisplayName(model.name)}
      about={model.description}
      isRecommended={model.name === RECOMMENDED_MODEL}
      speed={model.speed}
      accuracy={model.accuracy}
      size={model.size_mb}
      status={model.status}
      isCancelling={cancellingModels.has(model.name)}
      isSelected={selectedModel === model.name}
      onSelect={() => selectModel(model.name)}
      onDownload={() => downloadModel(model.name)}
      onCancel={() => cancelDownload(model.name)}
      onDelete={() => deleteModel(model.name)}
    />
  );

  const basicNames = Object.keys(WHISPER_MODEL_NAMES);
  const found = models.filter(({ name, description }) => matchOption(getDisplayName(name), query, ['Whisper', name, description ?? '']) > 0);
  const basicModels = found
    .filter(({ name }) => basicNames.includes(name))
    .sort((a, b) => basicNames.indexOf(a.name) - basicNames.indexOf(b.name));
  const otherModels = found.filter(({ name }) => !basicNames.includes(name));

  return (
    <ModelList
      title="Whisper models"
      ratings="Speed / Accuracy"
      isLoading={loading}
      error={error}
      onRetry={initializeModels}
      empty="No models found"
      query={query}
    >
      {basicModels.map(row)}
      {query !== '' && otherModels.map(row)}
      {!query && otherModels.length > 0 && (
        // Open if there is something to see: a model on this computer, a download or an error
        <Accordion
          type="single"
          collapsible
          defaultValue={otherModels.some(({ status }) => status !== 'Missing') ? 'more' : undefined}
        >
          <AccordionItem value="more" className="-mx-1">
            <AccordionTrigger className="px-1 font-normal text-ink-muted">More models</AccordionTrigger>
            <AccordionContent className="px-1 pb-0 [&>*]:border-t">{otherModels.map(row)}</AccordionContent>
          </AccordionItem>
        </Accordion>
      )}
    </ModelList>
  );
}
