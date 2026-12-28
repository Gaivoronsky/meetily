import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { invoke } from '@tauri-apps/api/core';
import { Trash2 } from 'lucide-react';
import { toast } from 'sonner';
import { useConfig } from '@/contexts/ConfigContext';
import { Button } from './ui/button';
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
}

const errorText = (error: unknown) => (error instanceof Error ? error.message : String(error));

export function TinyAsrModelManager({
  selectedModel,
  onModelSelect,
  autoSave = false,
}: TinyAsrModelManagerProps) {
  const { selectedLanguage, setSelectedLanguage } = useConfig();
  const [models, setModels] = useState<TinyAsrModelInfo[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [query, setQuery] = useState('');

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
    toast.success(`Switched to TinyASR: ${model.title}`, {
      description: languageSupported
        ? undefined
        : 'This model does not support your transcription language, so it was set to Auto Detect.',
    });
    onModelSelect?.(model.name);
  };

  // Listeners are registered once and read the latest handler and models from here.
  const latest = useRef({ models, selectModel });
  useEffect(() => {
    latest.current = { models, selectModel };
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
            if (model) void latest.current.selectModel(model);
          }),
          await listen<{ modelName: string; error: string }>('tinyasr-model-download-error', ({ payload }) => {
            setStatus(payload.modelName, 'Missing');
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
  }, [setStatus]);

  const downloadModel = async (model: TinyAsrModelInfo) => {
    setStatus(model.name, { Downloading: { progress: 0 } });
    try {
      await TinyAsrAPI.downloadModel(model.name);
    } catch (err) {
      // The error event has already told the user what went wrong.
      console.error('TinyASR download failed:', err);
      setStatus(model.name, 'Missing');
    }
  };

  const deleteModel = async (model: TinyAsrModelInfo) => {
    try {
      await TinyAsrAPI.deleteModel(model.name);
      setStatus(model.name, 'Missing');
      toast.success(`TinyASR: ${model.title} deleted`);
    } catch (err) {
      toast.error('Failed to delete the model', { description: errorText(err) });
    }
  };

  const visibleModels = useMemo(() => filterModels(models, query), [models, query]);

  if (loading) {
    return <div className="h-40 bg-gray-100 rounded-lg animate-pulse" />;
  }

  if (error) {
    return (
      <div className="bg-red-50 border border-red-200 rounded-lg p-4">
        <p className="text-sm text-red-800">Failed to load models</p>
        <p className="text-xs text-red-600 mt-1">{error}</p>
      </div>
    );
  }

  return (
    <div className="space-y-3">
      <p className="text-sm text-gray-600">
        Small models for one group of languages each. Less accurate than Parakeet, but about 20 times smaller.
      </p>
      <Input
        type="search"
        value={query}
        onChange={(event) => setQuery(event.target.value)}
        placeholder="Find a language"
        aria-label="Find a language"
      />
      <ul className="border border-gray-200 rounded-lg divide-y divide-gray-200 max-h-96 overflow-y-auto">
        {visibleModels.map((model) => (
          <ModelRow
            key={model.name}
            model={model}
            isSelected={model.name === selectedModel}
            onSelect={() => selectModel(model)}
            onDownload={() => downloadModel(model)}
            onCancel={() => TinyAsrAPI.cancelDownload(model.name)}
            onDelete={() => deleteModel(model)}
          />
        ))}
        {visibleModels.length === 0 && (
          <li className="p-4 text-sm text-gray-500">No TinyASR model for this language</li>
        )}
      </ul>
    </div>
  );
}

interface ModelRowProps {
  model: TinyAsrModelInfo;
  isSelected: boolean;
  onSelect: () => void;
  onDownload: () => void;
  onCancel: () => void;
  onDelete: () => void;
}

function ModelRow({ model, isSelected, onSelect, onDownload, onCancel, onDelete }: ModelRowProps) {
  const isAvailable = model.status === 'Available';
  const progress = typeof model.status === 'object' ? model.status.Downloading.progress : null;
  const isActive = isSelected && isAvailable;

  return (
    <li className={`p-3 ${isActive ? 'bg-blue-50' : 'bg-white'}`}>
      <div className="flex items-center justify-between gap-3">
        <div className="min-w-0">
          <p className="text-sm font-medium text-gray-900">{model.title}</p>
          <p className="text-xs text-gray-500">{model.size_mb} MB</p>
        </div>

        <div className="flex items-center gap-2 shrink-0">
          {isActive && <span className="text-xs font-medium text-blue-700">In use</span>}
          {isAvailable && !isSelected && (
            <>
              <Button type="button" size="sm" variant="outline" onClick={onSelect}>Use</Button>
              <Button
                type="button"
                size="icon"
                variant="ghost"
                onClick={onDelete}
                title="Delete model to free up space"
                aria-label={`Delete ${model.title}`}
              >
                <Trash2 className="h-4 w-4" />
              </Button>
            </>
          )}
          {progress !== null && (
            <Button type="button" size="sm" variant="ghost" onClick={onCancel}>Cancel</Button>
          )}
          {model.status === 'Missing' && (
            <Button type="button" size="sm" variant="blue" onClick={onDownload}>Download</Button>
          )}
        </div>
      </div>

      {progress !== null && (
        <div className="mt-2 flex items-center gap-2">
          <div
            className="h-1.5 flex-1 bg-gray-200 rounded-full overflow-hidden"
            role="progressbar"
            aria-valuenow={progress}
            aria-valuemin={0}
            aria-valuemax={100}
            aria-label={`Downloading ${model.title}`}
          >
            <div className="h-full bg-blue-600 transition-all" style={{ width: `${progress}%` }} />
          </div>
          <span className="text-xs text-gray-600 tabular-nums">{progress}%</span>
        </div>
      )}
    </li>
  );
}
