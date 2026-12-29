import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { invoke } from '@tauri-apps/api/core';
import { Search } from 'lucide-react';
import { toast } from 'sonner';
import { useConfig } from '@/contexts/ConfigContext';
import { errorText } from '@/lib/utils';
import { ModelList, ModelRow } from './ModelList';
import { matchOption } from './SearchSelect';
import { Input } from './ui/input';
import {
  TinyAsrAPI,
  TinyAsrDownloadProgressEvent,
  TinyAsrModelInfo,
  TinyAsrModelStatus,
  filterModels,
  supportsLanguage,
} from '../lib/tinyasr';

interface TinyAsrModelManagerProps {
  selectedModel?: string;
  onModelSelect?: (modelName: string) => void;
  autoSave?: boolean;
  /** A search for models of all lists, instead of the own one */
  query?: string;
  /** A finished download is also a choice, because only the models of this engine are shown */
  choosesDownloads?: boolean;
}

export function TinyAsrModelManager({
  selectedModel,
  onModelSelect,
  autoSave = false,
  query: outerQuery,
  choosesDownloads = true,
}: TinyAsrModelManagerProps) {
  const { selectedLanguage, setSelectedLanguage } = useConfig();
  const [models, setModels] = useState<TinyAsrModelInfo[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [ownQuery, setQuery] = useState('');
  const [attempt, setAttempt] = useState(0);

  const setStatus = useCallback((modelName: string, status: TinyAsrModelStatus) => {
    setModels((previous) => previous.map((model) => (
      model.name === modelName ? { ...model, status } : model
    )));
  }, []);

  const selectModel = async (model: TinyAsrModelInfo) => {
    if (autoSave) {
      try {
        await invoke('api_save_transcript_config', {
          provider: 'tinyasr',
          model: model.name,
          apiKey: null,
        });
      } catch (err) {
        toast.error('Failed to save the transcription model', { description: errorText(err) });
        return;
      }
    }

    // Recording refuses to start with a language the pack does not have.
    const languageSupported = supportsLanguage(model.languages, selectedLanguage);
    if (!languageSupported) setSelectedLanguage('auto');
    if (!languageSupported) {
      toast.info('The language is now Auto-detect', { description: 'This model does not support the one you had chosen.' });
    }
    onModelSelect?.(model.name);
  };

  // Listeners are registered once and read the latest handler and models from here.
  const latest = useRef({ models, selectModel, choosesDownloads });
  useEffect(() => {
    latest.current = { models, selectModel, choosesDownloads };
  });

  useEffect(() => {
    let disposed = false;
    const unlisteners: Array<() => void> = [];
    const titleOf = (name: string) => (
      latest.current.models.find((model) => model.name === name)?.title ?? name
    );

    const setup = async () => {
      try {
        unlisteners.push(
          await listen<TinyAsrDownloadProgressEvent>('tinyasr-model-download-progress', ({ payload }) => {
            setStatus(
              payload.modelName,
              payload.status === 'cancelled'
                ? 'Missing'
                : { Downloading: { progress: payload.progress } }
            );
          }),
          await listen<{ modelName: string }>('tinyasr-model-download-complete', ({ payload }) => {
            setStatus(payload.modelName, 'Available');
            const model = latest.current.models.find(({ name }) => name === payload.modelName);
            if (model && latest.current.choosesDownloads) void latest.current.selectModel(model);
          }),
          await listen<{ modelName: string; error: string }>('tinyasr-model-download-error', ({ payload }) => {
            setStatus(payload.modelName, { Error: payload.error });
            toast.error(`Failed to download TinyASR: ${titleOf(payload.modelName)}`, {
              description: payload.error,
              duration: 6000,
            });
          })
        );
        const available = await TinyAsrAPI.getAvailableModels();
        if (!disposed) setModels(available);
      } catch (err) {
        if (!disposed) setError(errorText(err));
      } finally {
        if (disposed) unlisteners.forEach((unlisten) => unlisten());
        else setLoading(false);
      }
    };
    void setup();

    return () => {
      disposed = true;
      unlisteners.forEach((unlisten) => unlisten());
    };
  }, [setStatus, attempt]);

  const retryLoading = () => {
    setError(null);
    setLoading(true);
    setAttempt(attempt + 1);
  };

  const downloadModel = async (model: TinyAsrModelInfo) => {
    setStatus(model.name, { Downloading: { progress: 0 } });
    try {
      await TinyAsrAPI.downloadModel(model.name);
    } catch (err) {
      // The error event has already told the user what went wrong.
      console.error('TinyASR download failed:', err);
      setStatus(model.name, { Error: errorText(err) });
    }
  };

  const deleteModel = async (model: TinyAsrModelInfo) => {
    try {
      await TinyAsrAPI.deleteModel(model.name);
      setStatus(model.name, 'Missing');
    } catch (err) {
      toast.error('Failed to delete the model', { description: errorText(err) });
    }
  };

  // "tinyasr" finds all of them
  const query = outerQuery === undefined ? ownQuery : matchOption('TinyASR', outerQuery) > 0 ? '' : outerQuery;
  const visibleModels = useMemo(() => filterModels(models, query), [models, query]);

  return (
    <ModelList
      title="TinyASR models"
      description="About 20 times smaller than Parakeet, but less accurate."
      action={outerQuery === undefined && models.length > 0 && (
        <div className="relative w-44 shrink-0">
          <Search aria-hidden="true" className="absolute left-2 top-1/2 size-3.5 -translate-y-1/2 text-ink-muted" />
          <Input
            type="search"
            className="pl-7"
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            placeholder="Find a language"
            aria-label="Find a language"
          />
        </div>
      )}
      isLoading={loading}
      error={error}
      onRetry={retryLoading}
      empty={query ? 'No TinyASR model for this language' : 'No models found'}
      query={outerQuery}
    >
      {visibleModels.map((model) => (
        <ModelRow
          key={model.name}
          id={`tinyasr/${model.name}`}
          name={model.title}
          size={model.size_mb}
          status={model.status}
          isSelected={model.name === selectedModel}
          onSelect={() => selectModel(model)}
          onDownload={() => downloadModel(model)}
          onCancel={() => TinyAsrAPI.cancelDownload(model.name)}
          onDelete={model.name === selectedModel ? undefined : () => deleteModel(model)}
        />
      ))}
    </ModelList>
  );
}
