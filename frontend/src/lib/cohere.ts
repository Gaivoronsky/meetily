import { invoke } from '@tauri-apps/api/core';
import type { TinyAsrModelInfo } from './tinyasr';

// Cohere Transcribe 2, matching src-tauri/src/cohere_engine

/** Its lists and downloads are like those of TinyASR */
export type CohereModelInfo = TinyAsrModelInfo;

/** All that these models know. Speech in another language comes out as nonsense. */
export const COHERE_LANGUAGES = ['ar', 'de', 'el', 'en', 'es', 'fr', 'it', 'ja', 'ko', 'nl', 'pl', 'pt', 'vi', 'zh'];

/** Said wherever such a model can be downloaded or chosen, because the list of 14 is long */
export const COHERE_LANGUAGES_NOTE = '14 languages, not Russian';

const MODELS: Record<string, { title: string; about: string }> = {
  'transcribe-2-nano': { title: 'Transcribe 2 Nano', about: `The small one. ${COHERE_LANGUAGES_NOTE}` },
  'transcribe-2': { title: 'Transcribe 2', about: `Fewer errors, but slower and four times as large. ${COHERE_LANGUAGES_NOTE}` },
};

/** Without "Cohere" */
export const cohereModelName = (name: string): string => MODELS[name]?.title ?? name;
export const cohereModelAbout = (name: string): string => MODELS[name]?.about ?? COHERE_LANGUAGES_NOTE;

// Tauri command wrappers for the Cohere backend
export const CohereAPI = {
  getAvailableModels: () => invoke<CohereModelInfo[]>('cohere_get_available_models'),
  downloadModel: (modelName: string) => invoke<void>('cohere_download_model', { modelName }),
  cancelDownload: (modelName: string) => invoke<boolean>('cohere_cancel_download', { modelName }),
  deleteModel: (modelName: string) => invoke<void>('cohere_delete_model', { modelName }),
};
