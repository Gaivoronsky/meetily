import { invoke } from '@tauri-apps/api/core';
import { emit } from '@tauri-apps/api/event';
import type { ModelConfig } from '@/components/ModelSettingsModal';

/** Makes another model the default for summaries, without the form of Settings > Summary. */
export async function chooseSummaryModel(config: ModelConfig, provider: ModelConfig['provider'], model: string): Promise<ModelConfig> {
  // The key belongs to the provider that was used before
  const updated: ModelConfig = { ...config, provider, model, apiKey: null };
  await invoke('api_save_model_config', {
    provider,
    model,
    whisperModel: updated.whisperModel,
    apiKey: null,
    ollamaEndpoint: updated.ollamaEndpoint ?? null,
  });
  await emit('model-config-updated', updated);
  return updated;
}
