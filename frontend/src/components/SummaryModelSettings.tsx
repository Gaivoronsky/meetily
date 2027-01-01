'use client';

import { useState, useEffect, useCallback } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { toast } from 'sonner';
import { ModelConfig, ModelSettingsModal } from '@/components/ModelSettingsModal';
import { FindTasksRow } from '@/components/Settings/FindTasksRow';
import { SummaryLanguageSettings } from '@/components/SummaryLanguageSettings';
import { SummaryTemplates } from '@/components/SummaryTemplates';
import { SummaryTemplateSettings } from '@/components/SummaryTemplateSettings';
import { SettingsGroup, SettingsRow } from './ui/settings-group';
import { Switch } from './ui/switch';
import { useConfig } from '@/contexts/ConfigContext';
import { errorText } from '@/lib/utils';

interface SummaryModelSettingsProps {
  refetchTrigger?: number; // Change this to trigger refetch
}

export function SummaryModelSettings({ refetchTrigger }: SummaryModelSettingsProps) {
  const [modelConfig, setModelConfig] = useState<ModelConfig>({
    provider: 'ollama',
    model: 'llama3.2:latest',
    whisperModel: 'large-v3',
    apiKey: null,
    ollamaEndpoint: null
  });

  const { isAutoSummary, toggleIsAutoSummary, rewritesContinued, setRewritesContinued } = useConfig();

  // Reusable fetch function
  const fetchModelConfig = useCallback(async () => {
    try {
      const data = await invoke('api_get_model_config') as any;
      if (data && data.provider !== null) {
        // Fetch API key if not included and provider requires it
        if (data.provider !== 'ollama' && data.provider !== 'builtin-ai' && !data.apiKey) {
          try {
            const apiKeyData = await invoke('api_get_api_key', {
              provider: data.provider
            }) as string;
            data.apiKey = apiKeyData;
          } catch (err) {
            console.error('Failed to fetch API key:', err);
          }
        }
        // Fetch Custom OpenAI config if that's the active provider
        if (data.provider === 'custom-openai') {
          try {
            const customConfig = (await invoke('api_get_custom_openai_config')) as any;
            if (customConfig) {
              data.customOpenAIDisplayName = customConfig.displayName || null;
              data.customOpenAIEndpoint = customConfig.endpoint || null;
              data.customOpenAIModel = customConfig.model || null;
              data.customOpenAIApiKey = customConfig.apiKey || null;
              data.maxTokens = customConfig.maxTokens || null;
              data.temperature = customConfig.temperature || null;
              data.topP = customConfig.topP || null;
              // For custom-openai, model field should match customOpenAIModel
              data.model = customConfig.model || data.model;
            }
          } catch (err) {
            console.error('Failed to fetch custom OpenAI config:', err);
          }
        }
        setModelConfig(data);
      }
    } catch (error) {
      console.error('Failed to fetch model config:', error);
      toast.error('Could not load the model settings', { description: errorText(error), duration: 10_000 });
    }
  }, []);

  // Fetch on mount
  useEffect(() => {
    fetchModelConfig();
  }, [fetchModelConfig]);

  // Refetch when trigger changes (optional external control)
  useEffect(() => {
    if (refetchTrigger !== undefined && refetchTrigger > 0) {
      fetchModelConfig();
    }
  }, [refetchTrigger, fetchModelConfig]);

  // Listen for model config updates from other components
  useEffect(() => {
    const setupListener = async () => {
      const { listen } = await import('@tauri-apps/api/event');
      const unlisten = await listen<ModelConfig>('model-config-updated', (event) => {
        setModelConfig(event.payload);
      });

      return unlisten;
    };

    let cleanup: (() => void) | undefined;
    setupListener().then(fn => cleanup = fn);

    return () => {
      cleanup?.();
    };
  }, []);

  // Save handler
  const handleSaveModelConfig = async (config: ModelConfig) => {
    try {
      await invoke('api_save_model_config', {
        provider: config.provider,
        model: config.model,
        whisperModel: config.whisperModel,
        apiKey: config.apiKey,
        ollamaEndpoint: config.ollamaEndpoint,
      });

      setModelConfig(config);

      // Emit event to sync other components
      const { emit } = await import('@tauri-apps/api/event');
      await emit('model-config-updated', config);

      toast.success('Model settings saved');
    } catch (error) {
      console.error('Error saving model config:', error);
      toast.error('Could not save the model settings', { description: errorText(error), duration: 10_000 });
    }
  };

  return (
    <div className="space-y-6">
      <SettingsGroup>
        <SettingsRow label="Write a summary after each recording" htmlFor="auto-summary">
          <Switch id="auto-summary" checked={isAutoSummary} onCheckedChange={toggleIsAutoSummary} />
        </SettingsRow>
        <SettingsRow
          label="Write it again after a meeting is continued" htmlFor="rewrite-continued"
          description={isAutoSummary
            ? 'Automatic summaries do this too, if you have not changed the old one.'
            : 'If the meeting has a summary that you have not changed. The old one stays in the earlier summaries. A model on the internet gets the whole meeting then, without a click.'}
        >
          <Switch id="rewrite-continued" checked={isAutoSummary || rewritesContinued} disabled={isAutoSummary} onCheckedChange={setRewritesContinued} />
        </SettingsRow>
        <FindTasksRow />
        <SummaryTemplateSettings />
        <SummaryLanguageSettings />
      </SettingsGroup>

      <ModelSettingsModal
        modelConfig={modelConfig}
        setModelConfig={setModelConfig}
        onSave={handleSaveModelConfig}
        skipInitialFetch={true}
      />

      <SummaryTemplates />
    </div>
  );
}
