import { invoke } from '@tauri-apps/api/core';

// Types for TinyASR (Telegram) integration, matching src-tauri/src/tinyasr_engine

export type TinyAsrModelStatus =
  | 'Available'
  | 'Missing'
  | { Downloading: { progress: number } };

export interface TinyAsrModelInfo {
  name: string;
  /** Languages of the pack, e.g. "English, Russian, Ukrainian" */
  title: string;
  size_mb: number;
  status: TinyAsrModelStatus;
  /** Language codes that can be selected for this pack */
  languages: string[];
}

export interface TinyAsrDownloadProgressEvent {
  modelName: string;
  progress: number;
  status: 'downloading' | 'cancelled';
}

export interface LanguageOption {
  code: string;
  name: string;
}

const AUTO_DETECT: LanguageOption = { code: 'auto', name: 'Auto Detect (Original Language)' };

const languageNames = new Intl.DisplayNames(['en'], { type: 'language' });

/** TinyASR packs know a few languages and cannot translate, so only those are offered. */
export function tinyAsrLanguageOptions(languages: string[]): LanguageOption[] {
  return [
    AUTO_DETECT,
    ...languages.map((code) => ({ code, name: languageNames.of(code) ?? code })),
  ];
}

/** Languages to offer for a transcription model; `all` applies to every other engine. */
export function languageOptionsForModel(
  model: { provider: string; languages?: string[] } | undefined,
  all: LanguageOption[]
): LanguageOption[] {
  return model?.provider === 'tinyasr' ? tinyAsrLanguageOptions(model.languages ?? []) : all;
}

/** Whether a pack can transcribe with this language preference. */
export function supportsLanguage(languages: string[], preference: string): boolean {
  return preference === 'auto' || preference === 'auto-translate' || languages.includes(preference);
}

/** Downloaded and downloading packs first; `query` matches language names and codes. */
export function filterModels(models: TinyAsrModelInfo[], query: string): TinyAsrModelInfo[] {
  const wanted = query.trim().toLowerCase();
  const matches = models.filter((model) => (
    !wanted
    || model.title.toLowerCase().includes(wanted)
    || model.languages.includes(wanted)
  ));
  return [
    ...matches.filter((model) => model.status !== 'Missing'),
    ...matches.filter((model) => model.status === 'Missing'),
  ];
}

// Tauri command wrappers for the TinyASR backend
export const TinyAsrAPI = {
  getAvailableModels: () => invoke<TinyAsrModelInfo[]>('tinyasr_get_available_models'),
  downloadModel: (modelName: string) => invoke<void>('tinyasr_download_model', { modelName }),
  cancelDownload: (modelName: string) => invoke<boolean>('tinyasr_cancel_download', { modelName }),
  deleteModel: (modelName: string) => invoke<void>('tinyasr_delete_model', { modelName }),
};
