'use client';

import React, { useCallback, useEffect, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { X } from 'lucide-react';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { Progress } from '@/components/ui/progress';
import { BuiltInAIAPI } from '@/lib/builtin-ai';
import { CohereAPI, cohereModelName } from '@/lib/cohere';
import { getDownloadTotalMb } from '@/lib/onboarding-summary-model';
import { getModelDisplayName, ParakeetAPI, type ParakeetDownloadProgressEvent } from '@/lib/parakeet';
import { languageNames, TinyAsrAPI } from '@/lib/tinyasr';
import { WHISPER_MODEL_NAMES, WhisperAPI } from '@/lib/whisper';

type Engine = 'parakeet' | 'whisper' | 'tinyasr' | 'cohere' | 'builtin-ai' | 'ollama';

interface Download {
  engine: Engine;
  model: string;
  /** 0 to 100 */
  progress: number;
  /** Only Parakeet and the local summary models tell the size and the speed */
  downloadedMb?: number;
  totalMb?: number;
  speedMbps?: number;
  status: 'downloading' | 'completed' | 'error' | 'cancelled';
  error?: string;
  isCancelling?: boolean;
  isHidden?: boolean;
}

interface EngineInfo {
  label: string;
  unit?: string;
  /** The names that the settings use */
  nameOf?: (model: string) => string;
  cancel?: (model: string) => Promise<unknown>;
}

const ENGINES: Record<Engine, EngineInfo> = {
  parakeet: { label: 'Parakeet', unit: 'MB', nameOf: getModelDisplayName, cancel: ParakeetAPI.cancelDownload },
  whisper: { label: 'Whisper', nameOf: (model) => WHISPER_MODEL_NAMES[model] ?? model, cancel: WhisperAPI.cancelDownload },
  tinyasr: {
    label: 'TinyASR',
    nameOf: (model) => model.split('-').map((code) => languageNames.of(code) ?? code).join(', '),
    cancel: TinyAsrAPI.cancelDownload,
  },
  cohere: { label: 'Cohere', nameOf: cohereModelName, cancel: CohereAPI.cancelDownload },
  'builtin-ai': { label: 'Summary', unit: 'MiB', cancel: BuiltInAIAPI.cancelDownload },
  ollama: { label: 'Ollama' },
};

/** How long a finished download stays in the panel */
const SHOWN_FOR_MS = { completed: 3000, cancelled: 5000, error: 10000 };

// Categorize error messages for better user experience
function categorizeError(error: string): string {
  const lowerError = error.toLowerCase();

  if (lowerError.includes('network') ||
    lowerError.includes('connection') ||
    lowerError.includes('timeout') ||
    lowerError.includes('failed to start download')) {
    return 'Network error - Check your internet connection';
  }

  if (lowerError.includes('status:') || lowerError.includes('http')) {
    return 'Server error - Download temporarily unavailable';
  }

  if (lowerError.includes('disk') ||
    lowerError.includes('write') ||
    lowerError.includes('file')) {
    return 'Storage error - Check available disk space';
  }

  if (lowerError.includes('invalid') || lowerError.includes('validation')) {
    return 'File validation failed - Please retry download';
  }

  // Fallback to original error
  return error;
}

/** A second request for a model is refused with an error, while the first one goes on */
const isAlreadyRunning = (error = '') => /already (in progress|downloading)/.test(error);

type DownloadId = Pick<Download, 'engine' | 'model'>;
const keyOf = ({ engine, model }: DownloadId) => `${engine}:${model}`;

/** Downloads of models, whichever part of the app started them. */
function useDownloads() {
  const [downloads, setDownloads] = useState<Map<string, Download>>(new Map());

  const update = useCallback((engine: Engine, model: string, data: Partial<Download> & Pick<Download, 'status'>) => {
    setDownloads((all) => {
      const key = keyOf({ engine, model });
      const known = all.get(key);
      const isSameRun = known?.status === 'downloading' && data.status === 'downloading';
      return new Map(all).set(key, {
        engine,
        model,
        progress: 0,
        ...known,
        // The end of a hidden download is shown, and so is the next one
        ...(!isSameRun && { isHidden: false, isCancelling: false, error: undefined }),
        ...data,
      });
    });
  }, []);

  const remove = useCallback((download: DownloadId) => {
    setDownloads((all) => {
      const rest = new Map(all);
      rest.delete(keyOf(download));
      return rest;
    });
  }, []);

  const hideAll = () => {
    setDownloads((all) => new Map(Array.from(all)
      .filter(([, { status }]) => status === 'downloading')
      .map(([key, download]) => [key, { ...download, isHidden: true }])));
  };

  // Whisper sends no event when a download is cancelled
  const checkWhisper = useCallback(async () => {
    const models = await WhisperAPI.getAvailableModels();
    setDownloads((all) => new Map(Array.from(all, ([key, download]) => {
      const state = models.find(({ name }) => name === download.model)?.status;
      const isRunning = typeof state === 'object' && 'Downloading' in state;
      if (download.engine !== 'whisper' || download.status !== 'downloading' || isRunning) return [key, download];
      return [key, { ...download, status: state === 'Available' ? 'completed' : 'cancelled', isHidden: false }];
    })));
  }, []);

  // It reports at least every 2 seconds while it is downloading
  useEffect(() => {
    if (!Array.from(downloads.values()).some(({ engine, status }) => engine === 'whisper' && status === 'downloading')) return;
    const timer = setInterval(() => {
      checkWhisper().catch((error) => console.error('Failed to check the download:', error));
    }, 5000);
    return () => clearInterval(timer);
  }, [downloads, checkWhisper]);

  const cancel = async ({ engine, model }: Download) => {
    update(engine, model, { status: 'downloading', isCancelling: true });
    try {
      await ENGINES[engine].cancel?.(model);
      if (engine === 'whisper') await checkWhisper();
    } catch (error) {
      update(engine, model, { status: 'downloading', isCancelling: false });
      toast.error('Could not cancel the download', { description: String(error) });
    }
  };

  useEffect(() => {
    const speechEngine = (engine: Engine, prefix: string) => [
      listen<ParakeetDownloadProgressEvent>(`${prefix}-progress`, ({ payload }) => {
        update(engine, payload.modelName, {
          progress: payload.progress,
          downloadedMb: payload.downloaded_mb,
          totalMb: payload.total_mb,
          speedMbps: payload.speed_mbps,
          status: payload.status ?? 'downloading',
        });
      }),
      listen<{ modelName: string }>(`${prefix}-complete`, ({ payload }) => {
        update(engine, payload.modelName, { status: 'completed' });
      }),
      listen<{ modelName: string; error: string }>(`${prefix}-error`, ({ payload }) => {
        if (isAlreadyRunning(payload.error)) return;
        update(engine, payload.modelName, { status: 'error', error: categorizeError(payload.error) });
      }),
    ];
    const removeOllama = ({ payload }: { payload: { modelName: string } }) => {
      remove({ engine: 'ollama', model: payload.modelName });
    };

    const listening = [
      ...speechEngine('parakeet', 'parakeet-model-download'),
      ...speechEngine('whisper', 'model-download'),
      ...speechEngine('tinyasr', 'tinyasr-model-download'),
      ...speechEngine('cohere', 'cohere-model-download'),
      listen<{
        model: string;
        progress: number;
        downloaded_mb?: number;
        total_mb?: number;
        speed_mbps?: number;
        status: string;
        error?: string;
      }>('builtin-ai-download-progress', ({ payload: { model, progress, downloaded_mb, total_mb, speed_mbps, status, error } }) => {
        // The list of these models does not tell why it failed, and its dialog may be over the panel
        if (status === 'error') {
          if (isAlreadyRunning(error)) return;
          remove({ engine: 'builtin-ai', model });
          toast.error(`Could not download ${model}`, {
            description: categorizeError(error || 'Download failed'),
            duration: SHOWN_FOR_MS.error,
          });
          return;
        }
        update('builtin-ai', model, {
          progress: progress ?? 0,
          downloadedMb: downloaded_mb,
          totalMb: getDownloadTotalMb(total_mb, model),
          speedMbps: speed_mbps,
          // Not at 100%: the file is checked then, which can still be cancelled
          status: status === 'completed' || status === 'cancelled' ? status : 'downloading',
        });
      }),
      listen<{ modelName: string; progress: number }>('ollama-model-download-progress', ({ payload }) => {
        update('ollama', payload.modelName, { progress: payload.progress, status: 'downloading' });
      }),
      // OllamaDownloadContext tells how it ended
      listen<{ modelName: string }>('ollama-model-download-complete', removeOllama),
      listen<{ modelName: string }>('ollama-model-download-error', removeOllama),
    ];

    return () => listening.forEach((stop) => { void stop.then((fn) => fn()); });
  }, [update, remove]);

  return { downloads: Array.from(downloads.values()), cancel, remove, hideAll };
}

function stateText({ engine, status, error, isCancelling, downloadedMb, totalMb, speedMbps }: Download) {
  if (status === 'error') return error || 'Download failed';
  if (status === 'completed') return 'Downloaded';
  if (status === 'cancelled') return 'Cancelled';
  if (isCancelling) return 'Cancelling...';
  if (!totalMb) return 'Downloading...';
  const { unit } = ENGINES[engine];
  return [
    `${(downloadedMb ?? 0).toFixed(0)} of ${totalMb.toFixed(0)} ${unit}`,
    speedMbps ? `${speedMbps.toFixed(1)} ${unit}/s` : null,
  ].filter(Boolean).join(' · ');
}

const STATE_COLOR = { downloading: 'text-ink-muted', cancelled: 'text-ink-muted', completed: 'text-ok-ink', error: 'text-danger-ink' };

interface DownloadItemProps {
  download: Download;
  onCancel: (download: Download) => void;
  onRemove: (download: DownloadId) => void;
}

function DownloadItem({ download, onCancel, onRemove }: DownloadItemProps) {
  const { engine, model, progress, status, isCancelling } = download;
  const { label, nameOf, cancel } = ENGINES[engine];
  const modelName = nameOf ? nameOf(model) : model;
  const name = `${label}: ${modelName}`;

  useEffect(() => {
    if (status === 'downloading') return;
    const timer = setTimeout(() => onRemove(download), SHOWN_FOR_MS[status]);
    return () => clearTimeout(timer);
  }, [status]);

  return (
    <li className="border-t border-line py-2">
      <span className="block truncate text-ctl" title={name}>{name}</span>
      {status === 'downloading' && (
        <div className="flex h-5 items-center gap-2">
          <Progress value={progress} aria-label={name} className="h-1 flex-1" />
          <span className="text-xs tabular-nums text-ink-muted">{Math.round(progress)}%</span>
          {cancel && (
            <Button
              variant="ghost"
              size="icon"
              className="-mr-1 size-5 rounded-sm"
              disabled={isCancelling}
              onClick={() => onCancel(download)}
              aria-label={`Cancel the download of ${modelName}`}
              title="Cancel"
            >
              <X />
            </Button>
          )}
        </div>
      )}
      <p
        // Only the end is read out, not every percent
        aria-live={status === 'downloading' ? 'off' : 'polite'}
        className={`break-words text-xs tabular-nums ${STATE_COLOR[status]}`}
      >
        {stateText(download)}
      </p>
    </li>
  );
}

/** All running downloads in one card in the sidebar, where it covers nothing. */
export function DownloadProgressToastProvider() {
  const { downloads, cancel, remove, hideAll } = useDownloads();
  const shown = downloads.filter(({ isHidden }) => !isHidden);
  if (shown.length === 0) return null;

  return (
    <section
      aria-label="Downloads"
      className="my-2 flex min-h-0 flex-col rounded-xl border border-line bg-popover px-3 pb-1 text-ink"
    >
      <div className="flex h-9 shrink-0 items-center justify-between">
        <h2 className="text-sm font-medium">Downloads</h2>
        <Button variant="ghost" size="sm" className="-mr-2 px-2" onClick={hideAll}>Hide</Button>
      </div>
      <ul className="-mx-3 min-h-0 overflow-y-auto px-3">
        {shown.map((download) => (
          <DownloadItem key={keyOf(download)} download={download} onCancel={cancel} onRemove={remove} />
        ))}
      </ul>
    </section>
  );
}
