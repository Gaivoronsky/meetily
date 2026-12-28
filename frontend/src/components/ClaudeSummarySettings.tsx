import React, { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { emit } from '@tauri-apps/api/event';
import { toast } from 'sonner';
import { CLAUDE_CODE_MODELS, ClaudeCodeStatus, claudeModelName } from '@/components/ClaudeCodeStatus';
import type { ModelConfig } from '@/components/ModelSettingsModal';
import { Button } from '@/components/ui/button';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';

/** Makes Claude Code the default for summaries. The Summary tab changes the same setting. */
export function ClaudeSummarySettings() {
  const [config, setConfig] = useState<ModelConfig | null>(null);

  useEffect(() => {
    invoke<ModelConfig | null>('api_get_model_config')
      .then((saved) => setConfig(saved ?? { provider: 'builtin-ai', model: '', whisperModel: 'large-v3' }))
      .catch((error) => toast.error('Could not load the summary model', { description: String(error) }));
  }, []);

  if (!config) return null;

  const isUsed = config.provider === 'claude-code';

  const chooseModel = async (model: string) => {
    // The key belongs to the provider that was used before
    const updated: ModelConfig = { ...config, provider: 'claude-code', model, apiKey: null };
    try {
      await invoke('api_save_model_config', {
        provider: updated.provider,
        model,
        whisperModel: updated.whisperModel,
        apiKey: null,
        ollamaEndpoint: updated.ollamaEndpoint ?? null,
      });
      setConfig(updated);
      await emit('model-config-updated', updated);
      toast.success(`${claudeModelName(model)} writes the summaries now`);
    } catch (error) {
      toast.error('Could not change the summary model', { description: String(error) });
    }
  };

  return (
    <div className="p-4 border rounded-lg space-y-4">
      <div className="flex items-center justify-between gap-4">
        <div className="flex-1">
          <div className="font-medium">Write Summaries with Claude</div>
          <div className="text-sm text-gray-600">
            {isUsed
              ? 'This is the default model. A single meeting can use another one. Other providers are in Settings > Summary.'
              : 'Meetily asks the Claude Code on this computer. No API key is needed.'}
          </div>
        </div>
        {isUsed ? (
          <Select value={config.model} onValueChange={chooseModel}>
            <SelectTrigger className="w-44" aria-label="Default Claude model">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {CLAUDE_CODE_MODELS.map((model) => (
                <SelectItem key={model} value={model}>{claudeModelName(model)}</SelectItem>
              ))}
            </SelectContent>
          </Select>
        ) : (
          <Button variant="outline" onClick={() => chooseModel(CLAUDE_CODE_MODELS[0])}>Use for Summaries</Button>
        )}
      </div>
      <ClaudeCodeStatus />
    </div>
  );
}
