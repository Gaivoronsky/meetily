import { invoke } from '@tauri-apps/api/core';
import { COHERE_LANGUAGES } from './cohere';

// Types for TinyASR (Telegram) integration, matching src-tauri/src/tinyasr_engine

export type TinyAsrModelStatus =
  | 'Available'
  | 'Missing'
  | { Downloading: { progress: number } }
  // Set by the model list: the backend forgets a failed download
  | { Error: string };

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

const AUTO_DETECT: LanguageOption = { code: 'auto', name: 'Auto-detect' };

export const languageNames = new Intl.DisplayNames(['en'], { type: 'language' });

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
  if (model?.provider === 'tinyasr') return tinyAsrLanguageOptions(model.languages ?? []);
  if (model?.provider === 'cohere') return tinyAsrLanguageOptions(COHERE_LANGUAGES);
  // The companies are not asked to translate
  return model?.provider === 'company' ? all.filter(({ code }) => code !== 'auto-translate') : all;
}

/**
 * Languages of a preference: "ru" or, for TinyASR, several like "ru,en".
 * Empty for automatic detection.
 */
export function selectedLanguages(preference: string): string[] {
  const codes = preference.split(',').filter(Boolean);
  return codes.some((code) => code === 'auto' || code === 'auto-translate') ? [] : codes;
}

/** Adds or removes a language. Without any language left, detection is automatic. */
export function toggleLanguage(preference: string, code: string): string {
  const selected = selectedLanguages(preference);
  const next = selected.includes(code)
    ? selected.filter((language) => language !== code)
    : [...selected, code];
  return next.join(',') || 'auto';
}

export function languagePreferenceName(preference: string, options: LanguageOption[]): string {
  const names = selectedLanguages(preference).map((code) => (
    options.find((option) => option.code === code)?.name ?? code
  ));
  return names.join(', ') || AUTO_DETECT.name;
}

/** Whether a pack can transcribe with this language preference. */
export function supportsLanguage(languages: string[], preference: string): boolean {
  return selectedLanguages(preference).every((code) => languages.includes(code));
}

/** The preference, or automatic detection if the model cannot use it. */
export function languageForModel(
  preference: string,
  model: { provider: string; languages?: string[] } | undefined
): string {
  if (!model) return preference;
  if (model.provider === 'parakeet') return 'auto';
  if (model.provider === 'tinyasr') {
    const usable = selectedLanguages(preference).length > 0
      && supportsLanguage(model.languages ?? [], preference);
    return usable ? preference : 'auto';
  }
  // It is told one language or none, and cannot translate
  if (model.provider === 'cohere') return COHERE_LANGUAGES.includes(preference) ? preference : 'auto';
  if (model.provider === 'company' && preference === 'auto-translate') return 'auto';
  // Other engines take a single language.
  return selectedLanguages(preference).length > 1 ? 'auto' : preference;
}

/** Downloaded and downloading packs first; `query` matches language names and codes. */
export function filterModels(models: TinyAsrModelInfo[], query: string): TinyAsrModelInfo[] {
  const wanted = query.trim().toLowerCase();
  const matches = models.filter((model) => (
    !wanted
    || model.title.toLowerCase().includes(wanted)
    || model.languages.some((code) => code === wanted || languageNames.of(code)?.toLowerCase().includes(wanted))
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
