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

/** An engine whose models have their own languages, with the same commands and events for each */
export interface ListedEngine {
  /** Also the start of the names of its events */
  provider: 'tinyasr' | 'cohere';
  name: string;
  title: string;
  description: React.ReactNode;
  /** What a model is good for */
  about?: (modelName: string) => string;
  api: typeof TinyAsrAPI;
}

const TINYASR: ListedEngine = {
  provider: 'tinyasr',
  name: 'TinyASR',
  title: 'TinyASR models',
  description: 'About 20 times smaller than Parakeet, but less accurate.',
  api: TinyAsrAPI,
};

export interface TinyAsrModelManagerProps {
  selectedModel?: string;
  onModelSelect?: (modelName: string) => void;
  autoSave?: boolean;
  /** A search for models of all lists, instead of the own one */
  query?: string;
  /** A finished download is also a choice, because only the models of this engine are shown */
  choosesDownloads?: boolean;
  engine?: ListedEngine;
}

export function TinyAsrModelManager({
  selectedModel,
  onModelSelect,
  autoSave = false,
  query: outerQuery,
  choosesDownloads = true,
  engine = TINYASR,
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
          provider: engine.provider,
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
      toast.info('The language is now Auto-detect', { description: `This model does not support the one you had chosen.${engine === TINYASR ? '' : ' Speech in it would be written down wrongly.'}` });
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
          await listen<TinyAsrDownloadProgressEvent>(`${engine.provider}-model-download-progress`, ({ payload }) => {
            setStatus(
              payload.modelName,
              payload.status === 'cancelled'
                ? 'Missing'
                : { Downloading: { progress: payload.progress } }
            );
          }),
          await listen<{ modelName: string }>(`${engine.provider}-model-download-complete`, ({ payload }) => {
            setStatus(payload.modelName, 'Available');
            const model = latest.current.models.find(({ name }) => name === payload.modelName);
            if (model && latest.current.choosesDownloads) void latest.current.selectModel(model);
          }),
          await listen<{ modelName: string; error: string }>(`${engine.provider}-model-download-error`, ({ payload }) => {
            setStatus(payload.modelName, { Error: payload.error });
            toast.error(`Failed to download ${engine.name}: ${titleOf(payload.modelName)}`, {
              description: payload.error,
              duration: 6000,
            });
          })
        );
        const available = await engine.api.getAvailableModels();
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
  }, [setStatus, attempt, engine]);

  const retryLoading = () => {
    setError(null);
    setLoading(true);
    setAttempt(attempt + 1);
  };

  const downloadModel = async (model: TinyAsrModelInfo) => {
    setStatus(model.name, { Downloading: { progress: 0 } });
    try {
      await engine.api.downloadModel(model.name);
    } catch (err) {
      // The error event has already told the user what went wrong.
      console.error(`${engine.name} download failed:`, err);
      setStatus(model.name, { Error: errorText(err) });
    }
  };

  const deleteModel = async (model: TinyAsrModelInfo) => {
    try {
      await engine.api.deleteModel(model.name);
      setStatus(model.name, 'Missing');
    } catch (err) {
      toast.error('Failed to delete the model', { description: errorText(err) });
    }
  };

  // The name of the engine finds all of them
  const query = outerQuery === undefined ? ownQuery : matchOption(engine.name, outerQuery) > 0 ? '' : outerQuery;
  const visibleModels = useMemo(() => filterModels(models, query), [models, query]);

  return (
    <ModelList
      title={engine.title}
      description={engine.description}
      action={engine === TINYASR && outerQuery === undefined && models.length > 0 && (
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
      empty={query ? `No ${engine.name} model for this language` : 'No models found'}
      query={outerQuery}
    >
      {visibleModels.map((model) => (
        <ModelRow
          key={model.name}
          id={`${engine.provider}/${model.name}`}
          name={model.title}
          about={engine.about?.(model.name)}
          size={model.size_mb}
          status={model.status}
          isSelected={model.name === selectedModel}
          onSelect={() => selectModel(model)}
          onDownload={() => downloadModel(model)}
          onCancel={() => engine.api.cancelDownload(model.name)}
          onDelete={model.name === selectedModel ? undefined : () => deleteModel(model)}
        />
      ))}
    </ModelList>
  );
}
