import React, { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { emit } from '@tauri-apps/api/event';
import { toast } from 'sonner';
import { CLAUDE_CODE_MODELS, ClaudeCodeStatus, claudeModelName } from '@/components/ClaudeCodeStatus';
import { ClaudeModelSelect } from '@/components/ClaudeModelSelect';
import type { ModelConfig } from '@/components/ModelSettingsModal';
import { Button } from '@/components/ui/button';
import { SettingsBlock, SettingsError, SettingsGroup, SettingsRow } from '@/components/ui/settings-group';

/** Makes Claude Code the default for summaries. Settings > Summary changes the same setting. */
export function ClaudeSummarySettings({ title }: { title?: string }) {
  const [config, setConfig] = useState<ModelConfig | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(() => {
    invoke<ModelConfig | null>('api_get_model_config')
      .then((saved) => {
        setConfig(saved ?? { provider: 'builtin-ai', model: '', whisperModel: 'large-v3' });
        setError(null);
      })
      .catch((error) => setError(String(error)));
  }, []);
  useEffect(load, [load]);

  if (!config) {
    return error && (
      <SettingsGroup title={title}>
        <SettingsError message="Could not load the summary model" error={error} onRetry={load} />
      </SettingsGroup>
    );
  }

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
    } catch (error) {
      toast.error('Could not change the summary model', { description: String(error) });
    }
  };

  return (
    <SettingsGroup title={title}>
      <SettingsRow
        label="Write summaries with Claude"
        description={isUsed
          ? 'The default model, also for the chat. A single meeting can use another one. Other providers are in Settings > Summary.'
          : 'Meetily asks the Claude Code on this computer. No API key is needed.'}
      >
        {isUsed ? (
          <ClaudeModelSelect label="Default Claude model" value={config.model} onChange={chooseModel} />
        ) : (
          <Button variant="outline" onClick={() => chooseModel(CLAUDE_CODE_MODELS[0])}>Use for summaries</Button>
        )}
      </SettingsRow>
      <SettingsBlock><ClaudeCodeStatus /></SettingsBlock>
    </SettingsGroup>
  );
}
