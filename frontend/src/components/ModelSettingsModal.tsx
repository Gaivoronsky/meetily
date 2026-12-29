import { useState, useEffect, useRef } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Button } from '@/components/ui/button';
import { useOllamaDownload } from '@/contexts/OllamaDownloadContext';
import { ApiKeyInput } from '@/components/ApiKeyInput';
import { BuiltInModelManager } from '@/components/BuiltInModelManager';
import { ModelList, ModelRow } from '@/components/ModelList';
import { SearchSelect } from '@/components/SearchSelect';
import { Input } from '@/components/ui/input';
import { SettingsBlock, SettingsError, SettingsGroup, SettingsRow } from '@/components/ui/settings-group';
import { useConfig } from '@/contexts/ConfigContext';
import { keysPlace, keysProblem, WAITING_FOR_KEYS } from '@/lib/apiKeys';
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select';
import { AlertCircle, CheckCircle2, ChevronRight, ExternalLink, Loader2, Search, XCircle } from 'lucide-react';
import { cn, errorText, isOllamaNotInstalledError } from '@/lib/utils';
import { toast } from 'sonner';

import { CLAUDE_CODE_MODELS, ClaudeCodeStatus, claudeModelName } from '@/components/ClaudeCodeStatus';

export interface ModelConfig {
  provider: 'ollama' | 'groq' | 'claude' | 'claude-code' | 'openai' | 'openrouter' | 'gemini' | 'grok' | 'builtin-ai' | 'custom-openai';
  model: string;
  whisperModel: string;
  apiKey?: string | null;
  ollamaEndpoint?: string | null;
  // Custom OpenAI fields
  customOpenAIEndpoint?: string | null;
  customOpenAIModel?: string | null;
  customOpenAIApiKey?: string | null;
  maxTokens?: number | null;
  temperature?: number | null;
  topP?: number | null;
}

interface OllamaModel {
  name: string;
  id: string;
  size: string;
  modified: string;
}

interface OpenRouterModel {
  id: string;
  name: string;
  context_length?: number;
  prompt_price?: string;
  completion_price?: string;
}

// Fallback models for when API fetch fails or no API key provided
export const OPENAI_FALLBACK_MODELS = [
  'gpt-4o',
  'gpt-4o-mini',
  'gpt-4-turbo',
  'gpt-4',
  'gpt-3.5-turbo',
  'o1',
  'o1-mini',
  'o3',
  'o3-mini',
];

export const CLAUDE_FALLBACK_MODELS = [
  'claude-sonnet-4-5-20250929',
  'claude-haiku-4-5-20251001',
  'claude-opus-4-5-20251101',
  'claude-3-5-sonnet-latest',
];

export const GROQ_FALLBACK_MODELS = [
  'llama-3.3-70b-versatile',
  'llama-3.1-70b-versatile',
  'mixtral-8x7b-32768',
  'gemma2-9b-it',
];

/** From https://aistudio.google.com/docs/models */
export const GEMINI_FALLBACK_MODELS = ['gemini-3.8-flash', 'gemini-3.5-flash-lite'];

/** From https://docs.grok.com/docs/models */
export const GROK_FALLBACK_MODELS = ['grok-4.7', 'grok-4.6', 'grok-4.5'];

const PROVIDERS: Array<{ value: ModelConfig['provider']; name: string; about: string }> = [
  { value: 'builtin-ai', name: 'Built-in AI', about: 'Runs on this computer' },
  { value: 'claude-code', name: 'Claude Code', about: 'Uses your Claude account' },
  { value: 'claude', name: 'Claude API', about: 'Needs an API key' },
  { value: 'custom-openai', name: 'Custom server', about: 'An OpenAI-compatible server' },
  // Terms: https://aistudio.google.com/docs/terms
  { value: 'gemini', name: 'Gemini', about: 'Needs an API key. With a free key, Google may use the texts' },
  { value: 'grok', name: 'Grok', about: 'Needs an API key of xAI' },
  { value: 'groq', name: 'Groq', about: 'Needs an API key' },
  { value: 'ollama', name: 'Ollama', about: 'Your own Ollama models' },
  { value: 'openai', name: 'OpenAI', about: 'Needs an API key' },
  { value: 'openrouter', name: 'OpenRouter', about: 'Needs an API key' },
];

/** Providers that list the models a key gives access to */
export const MODEL_LIST_COMMANDS: Partial<Record<ModelConfig['provider'], string>> = {
  openai: 'get_openai_models',
  claude: 'get_anthropic_models',
  groq: 'get_groq_models',
  gemini: 'get_gemini_models',
  grok: 'get_grok_models',
};

const RECOMMENDED_OLLAMA_MODEL = 'gemma3:1b';

interface ModelSettingsModalProps {
  modelConfig: ModelConfig;
  setModelConfig: (config: ModelConfig | ((prev: ModelConfig) => ModelConfig)) => void;
  onSave: (config: ModelConfig) => void;
  skipInitialFetch?: boolean; // Optional: skip fetching config from backend if parent manages it
  layout?: 'inline' | 'dialog';
}

async function openOllamaDownload() {
  try {
    await invoke('open_external_url', { url: 'https://ollama.com/download' });
  } catch (error) {
    console.error('Failed to open Ollama download page:', error);
    toast.error('Could not open this link. Please check your default browser and try again.');
  }
}

export function ModelSettingsModal({
  modelConfig: propsModelConfig,
  setModelConfig: propsSetModelConfig,
  onSave,
  skipInitialFetch = false,
  layout = 'inline',
}: ModelSettingsModalProps) {
  // Use ConfigContext if available, fallback to props for backward compatibility
  const configContext = useConfig();
  const savedConfig = configContext?.modelConfig || propsModelConfig;
  const setSavedConfig = configContext?.setModelConfig || propsSetModelConfig;
  // The form edits a copy: the next summary uses the saved config, and a provider that was only
  // looked at must not get the transcript.
  const [modelConfig, setModelConfig] = useState<ModelConfig>(savedConfig);
  useEffect(() => {
    setModelConfig(savedConfig);
  }, [savedConfig]);
  const { providerApiKeys, apiKeysStatus, askForApiKeys } = configContext ?? {};

  const [models, setModels] = useState<OllamaModel[]>([]);
  const [error, setError] = useState<string>('');
  const [apiKey, setApiKey] = useState<string | null>(modelConfig.apiKey || null);
  const [isApiKeyLocked, setIsApiKeyLocked] = useState<boolean>(!!modelConfig.apiKey?.trim());
  const [openRouterModels, setOpenRouterModels] = useState<OpenRouterModel[]>([]);
  const [openRouterError, setOpenRouterError] = useState<string>('');
  const [isLoadingOpenRouter, setIsLoadingOpenRouter] = useState<boolean>(false);
  const [ollamaEndpoint, setOllamaEndpoint] = useState<string>(modelConfig.ollamaEndpoint || '');
  const [isLoadingOllama, setIsLoadingOllama] = useState<boolean>(false);
  const [lastFetchedEndpoint, setLastFetchedEndpoint] = useState<string>(modelConfig.ollamaEndpoint || '');
  const [endpointValidationState, setEndpointValidationState] = useState<'valid' | 'invalid' | 'none'>('none');
  const [hasAutoFetched, setHasAutoFetched] = useState<boolean>(false);
  const [searchQuery, setSearchQuery] = useState<string>('');
  const [isEndpointSectionCollapsed, setIsEndpointSectionCollapsed] = useState<boolean>(true); // Collapsed by default
  const [ollamaNotInstalled, setOllamaNotInstalled] = useState<boolean>(false); // Track if Ollama is not installed

  // Custom OpenAI state
  const [customOpenAIEndpoint, setCustomOpenAIEndpoint] = useState<string>(modelConfig.customOpenAIEndpoint || '');
  const [customOpenAIModel, setCustomOpenAIModel] = useState<string>(modelConfig.customOpenAIModel || '');
  const [customOpenAIApiKey, setCustomOpenAIApiKey] = useState<string>(modelConfig.customOpenAIApiKey || '');
  const [customMaxTokens, setCustomMaxTokens] = useState<string>(modelConfig.maxTokens?.toString() || '');
  const [customTemperature, setCustomTemperature] = useState<string>(modelConfig.temperature?.toString() || '');
  const [customTopP, setCustomTopP] = useState<string>(modelConfig.topP?.toString() || '');
  const [isCustomOpenAIAdvancedOpen, setIsCustomOpenAIAdvancedOpen] = useState<boolean>(false);
  const [isTestingConnection, setIsTestingConnection] = useState<boolean>(false);
  const [loadedServer, setLoadedServer] = useState<{ hasKey: boolean } | null>(null);

  // Models that the companies list for the API key
  const [listedModels, setListedModels] = useState<Partial<Record<ModelConfig['provider'], string[]>>>({});
  const [isLoadingListed, setIsLoadingListed] = useState<boolean>(false);

  // Use global download context instead of local state
  const { isDownloading, getProgress, downloadingModels } = useOllamaDownload();

  // Cache models by endpoint to avoid refetching when reverting endpoint changes
  const modelsCache = useRef<Map<string, OllamaModel[]>>(new Map());

  // URL validation helper
  const validateOllamaEndpoint = (url: string): boolean => {
    if (!url.trim()) return true; // Empty is valid (uses default)
    try {
      const parsed = new URL(url);
      return parsed.protocol === 'http:' || parsed.protocol === 'https:';
    } catch {
      return false;
    }
  };

  // Debounced URL validation with visual feedback
  useEffect(() => {
    const timer = setTimeout(() => {
      const trimmed = ollamaEndpoint.trim();

      if (!trimmed) {
        setEndpointValidationState('none');
      } else if (validateOllamaEndpoint(trimmed)) {
        setEndpointValidationState('valid');
      } else {
        setEndpointValidationState('invalid');
      }
    }, 500); // 500ms debounce

    return () => clearTimeout(timer);
  }, [ollamaEndpoint]);

  // Auto-unlock when API key becomes empty, 
  useEffect(() => {
    const hasContent = !!apiKey?.trim();
    if (!hasContent) {
      setIsApiKeyLocked(false);
    }
  }, [apiKey]);

  const modelOptions: Record<string, string[]> = {
    ollama: models.map((model) => model.name),
    claude: listedModels.claude?.length ? listedModels.claude : CLAUDE_FALLBACK_MODELS,
    'claude-code': CLAUDE_CODE_MODELS,
    groq: listedModels.groq?.length ? listedModels.groq : GROQ_FALLBACK_MODELS,
    openai: listedModels.openai?.length ? listedModels.openai : OPENAI_FALLBACK_MODELS,
    openrouter: openRouterModels.map((m) => m.id),
    gemini: listedModels.gemini?.length ? listedModels.gemini : GEMINI_FALLBACK_MODELS,
    grok: listedModels.grok?.length ? listedModels.grok : GROK_FALLBACK_MODELS,
    'builtin-ai': [], // BuiltInModelManager has the list and chooses the first model
    'custom-openai': customOpenAIModel ? [customOpenAIModel] : [], // User specifies model manually
  };

  const requiresApiKey =
    modelConfig.provider === 'claude' ||
    modelConfig.provider === 'groq' ||
    modelConfig.provider === 'gemini' ||
    modelConfig.provider === 'grok' ||
    modelConfig.provider === 'openai' ||
    modelConfig.provider === 'openrouter';

  // Check if Ollama endpoint has changed but models haven't been fetched yet
  const ollamaEndpointChanged = modelConfig.provider === 'ollama' &&
    ollamaEndpoint.trim() !== lastFetchedEndpoint.trim();

  // Custom OpenAI validation
  const isCustomOpenAIInvalid = modelConfig.provider === 'custom-openai' && (
    !customOpenAIEndpoint.trim() ||
    !customOpenAIModel.trim()
  );

  // An empty field would look as if there was no key, and a new one would replace a key that nobody has seen
  const hasKey = modelConfig.provider !== 'custom-openai' ? !!providerApiKeys?.[modelConfig.provider as keyof typeof providerApiKeys]?.trim()
    : savedConfig.customOpenAIEndpoint ? !!savedConfig.customOpenAIApiKey : !!loadedServer?.hasKey;
  const isKeyKnown = modelConfig.provider === 'custom-openai' ? !!loadedServer || !!savedConfig.customOpenAIEndpoint : !requiresApiKey || hasKey;
  const isKeyHidden = !isKeyKnown && (!apiKeysStatus || apiKeysStatus.error !== null);

  // What has to be done before the form can be saved
  const missing = isKeyHidden ? (apiKeysStatus ? 'The API keys are not known' : 'Waiting for the keychain')
    : requiresApiKey && !apiKey?.trim() ? 'Enter the API key first'
    : ollamaEndpointChanged ? 'Fetch the models of the new endpoint first'
      : isCustomOpenAIInvalid ? 'Enter the endpoint and the model name first'
        : null;

  useEffect(() => {
    const fetchModelConfig = async () => {
      // The parent component manages the config
      if (skipInitialFetch) return;

      try {
        const data = (await invoke('api_get_model_config')) as any;
        if (data && data.provider !== null) {
          setSavedConfig(data);

          // Fetch API key if not included in response and provider requires it
          if (data.provider !== 'ollama' && !data.apiKey) {
            try {
              const apiKeyData = await invoke('api_get_api_key', {
                provider: data.provider
              }) as string;
              data.apiKey = apiKeyData;
              setApiKey(apiKeyData);
            } catch (err) {
              console.error('Failed to fetch API key:', err);
            }
          }

          // Sync ollamaEndpoint state with fetched config
          if (data.ollamaEndpoint) {
            setOllamaEndpoint(data.ollamaEndpoint);
            // Don't set lastFetchedEndpoint here - it will be set after successful model fetch
          }

          // Fetch Custom OpenAI config if that's the active provider
          if (data.provider === 'custom-openai') {
            try {
              const customConfig = (await invoke('api_get_custom_openai_config')) as any;
              if (customConfig) {
                setCustomOpenAIEndpoint(customConfig.endpoint || '');
                setCustomOpenAIModel(customConfig.model || '');
                setCustomOpenAIApiKey(customConfig.apiKey || '');
                setCustomMaxTokens(customConfig.maxTokens?.toString() || '');
                setCustomTemperature(customConfig.temperature?.toString() || '');
                setCustomTopP(customConfig.topP?.toString() || '');
              }
            } catch (err) {
              console.error('Failed to fetch custom OpenAI config:', err);
            }
          }
        }
      } catch (error) {
        console.error('Failed to fetch model config:', error);
      }
    };

    fetchModelConfig();
  }, [skipInitialFetch]);

  // Sync ollamaEndpoint state when modelConfig.ollamaEndpoint changes from parent
  useEffect(() => {
    const endpoint = modelConfig.ollamaEndpoint || '';
    if (endpoint !== ollamaEndpoint) {
      setOllamaEndpoint(endpoint);
      // Don't set lastFetchedEndpoint here - only after successful model fetch
    }
  }, [modelConfig.ollamaEndpoint, modelConfig.provider]);

  // Sync custom OpenAI state from modelConfig (context or props)
  useEffect(() => {
    if (modelConfig.provider === 'custom-openai') {
      // Always sync from modelConfig (which comes from context if available)
      setCustomOpenAIEndpoint(modelConfig.customOpenAIEndpoint || '');
      setCustomOpenAIModel(modelConfig.customOpenAIModel || '');
      setCustomOpenAIApiKey(modelConfig.customOpenAIApiKey || '');
      setCustomMaxTokens(modelConfig.maxTokens?.toString() || '');
      setCustomTemperature(modelConfig.temperature?.toString() || '');
      setCustomTopP(modelConfig.topP?.toString() || '');
    }
  }, [
    modelConfig.provider,
    modelConfig.customOpenAIEndpoint,
    modelConfig.customOpenAIModel,
    modelConfig.customOpenAIApiKey,
    modelConfig.maxTokens,
    modelConfig.temperature,
    modelConfig.topP
  ]);

  // Reset hasAutoFetched flag and clear models when switching away from Ollama
  useEffect(() => {
    if (modelConfig.provider !== 'ollama') {
      setHasAutoFetched(false); // Reset flag so it can auto-fetch again if user switches back
      setModels([]); // Clear models list
      setError(''); // Clear any error state
      setOllamaNotInstalled(false); // Reset installation status
    }
  }, [modelConfig.provider]);

  // Handle endpoint changes - restore cached models or clear
  useEffect(() => {
    if (modelConfig.provider === 'ollama' &&
      ollamaEndpoint.trim() !== lastFetchedEndpoint.trim()) {

      // Check if we have cached models for this endpoint (including empty endpoint = default)
      const cachedModels = modelsCache.current.get(ollamaEndpoint.trim());

      if (cachedModels && cachedModels.length > 0) {
        // Restore cached models and update tracking
        setModels(cachedModels);
        setLastFetchedEndpoint(ollamaEndpoint.trim());
        setError('');
      } else {
        // No cache - clear models and allow refetch
        setHasAutoFetched(false);
        setModels([]);
        setError('');
      }
    }
  }, [ollamaEndpoint, lastFetchedEndpoint, modelConfig.provider]);

  // Sync local apiKey state when provider changes
  useEffect(() => {
    if (providerApiKeys && requiresApiKey && modelConfig.provider !== 'custom-openai') {
      const correctKey = providerApiKeys[modelConfig.provider as keyof typeof providerApiKeys];
      if (correctKey !== apiKey) {
        setApiKey(correctKey || '');
        setIsApiKeyLocked(!!correctKey?.trim());
      }
    }
  }, [modelConfig.provider, providerApiKeys, requiresApiKey]);

  // Manual fetch function for Ollama models
  const fetchOllamaModels = async (silent = false) => {
    const trimmedEndpoint = ollamaEndpoint.trim();

    // Validate URL if provided
    if (trimmedEndpoint && !validateOllamaEndpoint(trimmedEndpoint)) {
      const errorMsg = 'Invalid Ollama endpoint URL. Must start with http:// or https://';
      setError(errorMsg);
      if (!silent) {
        toast.error(errorMsg);
      }
      return;
    }

    setIsLoadingOllama(true);
    setError(''); // Clear previous errors

    try {
      const endpoint = trimmedEndpoint || null;
      const modelList = (await invoke('get_ollama_models', { endpoint })) as OllamaModel[];
      setModels(modelList);
      setLastFetchedEndpoint(trimmedEndpoint); // Track successful fetch

      // Cache the fetched models for this endpoint
      modelsCache.current.set(trimmedEndpoint, modelList);

      // Successfully fetched models, Ollama is installed
      setOllamaNotInstalled(false);
    } catch (err) {
      const errorMsg = errorText(err);
      setError(errorMsg);

      // Check if error indicates Ollama is not installed
      if (isOllamaNotInstalledError(errorMsg)) {
        setOllamaNotInstalled(true);
      } else {
        setOllamaNotInstalled(false);
      }

      if (!silent) {
        toast.error(errorMsg);
      }
      console.error('Error loading models:', err);
    } finally {
      setIsLoadingOllama(false);
    }
  };

  // Auto-fetch models on initial load only (not on endpoint changes)
  useEffect(() => {
    let mounted = true;

    const initialLoad = async () => {
      // Only auto-fetch on initial load if:
      // 1. Provider is ollama
      // 2. Haven't fetched yet
      // 3. Component is still mounted
      // If skipInitialFetch is true, fetch silently (no error toasts)
      if (modelConfig.provider === 'ollama' &&
        !hasAutoFetched &&
        mounted) {
        await fetchOllamaModels(skipInitialFetch); // Silent if skipInitialFetch=true
        setHasAutoFetched(true);
      }
    };

    initialLoad();

    return () => {
      mounted = false;
    };
  }, [modelConfig.provider]); // Only depend on provider, NOT endpoint

  const loadOpenRouterModels = async () => {
    if (openRouterModels.length > 0) return; // Already loaded

    try {
      setIsLoadingOpenRouter(true);
      setOpenRouterError('');
      const data = (await invoke('get_openrouter_models')) as OpenRouterModel[];
      setOpenRouterModels(data);
    } catch (err) {
      console.error('Error loading OpenRouter models:', err);
      setOpenRouterError(errorText(err));
    } finally {
      setIsLoadingOpenRouter(false);
    }
  };

  // Also when OpenRouter was saved before
  useEffect(() => {
    if (modelConfig.provider === 'openrouter') loadOpenRouterModels();
  }, [modelConfig.provider]);

  // Fetch the models of the key when the user stops typing it. Without them the fallback lists are shown.
  useEffect(() => {
    const { provider } = modelConfig;
    const command = MODEL_LIST_COMMANDS[provider];
    if (!command || !apiKey?.trim()) return;

    let isCurrent = true;
    setIsLoadingListed(true);
    const timer = setTimeout(async () => {
      let ids: string[] = [];
      try {
        ids = (await invoke<Array<{ id: string }>>(command, { apiKey })).map(({ id }) => id);
      } catch (err) {
        console.error(`Error loading ${provider} models:`, err);
      }
      if (!isCurrent) return; // The key or the provider has changed since
      setListedModels((prev) => ({ ...prev, [provider]: ids }));
      setIsLoadingListed(false);
    }, 400);

    return () => {
      isCurrent = false;
      clearTimeout(timer);
      setIsLoadingListed(false);
    };
  }, [modelConfig.provider, apiKey]);

  // Restore cached model when async model lists become available
  useEffect(() => {
    const providerModels = modelOptions[modelConfig.provider];
    if (!providerModels || providerModels.length === 0) return;

    // If current model is already valid, nothing to do
    if (modelConfig.model && providerModels.includes(modelConfig.model)) return;

    // Try to restore from localStorage cache
    const map = JSON.parse(localStorage.getItem('providerModelMap') || '{}');
    const cachedModel = map[modelConfig.provider];
    if (cachedModel && providerModels.includes(cachedModel)) {
      setModelConfig((prev: ModelConfig) => ({ ...prev, model: cachedModel }));
    }
  }, [models, openRouterModels, listedModels, modelConfig.provider]);

  const handleSave = async () => {
    // For custom-openai provider, save the custom config first
    if (modelConfig.provider === 'custom-openai') {
      try {
        await invoke('api_save_custom_openai_config', {
          endpoint: customOpenAIEndpoint.trim(),
          apiKey: customOpenAIApiKey.trim() || null,
          model: customOpenAIModel.trim(),
          maxTokens: customMaxTokens ? parseInt(customMaxTokens, 10) : null,
          temperature: customTemperature ? parseFloat(customTemperature) : null,
          topP: customTopP ? parseFloat(customTopP) : null,
        });
      } catch (err) {
        console.error('Failed to save custom OpenAI config:', err);
        toast.error('Failed to save custom OpenAI configuration', { description: errorText(err) });
        return;
      }
    }

    const updatedConfig = {
      ...modelConfig,
      // Not the key of a provider that was shown before
      apiKey: requiresApiKey && typeof apiKey === 'string' ? apiKey.trim() || null : null,
      ollamaEndpoint: modelConfig.provider === 'ollama'
        ? (ollamaEndpoint.trim() || null)
        : (modelConfig.ollamaEndpoint || null),
      // Include custom OpenAI fields
      customOpenAIEndpoint: modelConfig.provider === 'custom-openai' ? customOpenAIEndpoint.trim() : null,
      customOpenAIModel: modelConfig.provider === 'custom-openai' ? customOpenAIModel.trim() : null,
      customOpenAIApiKey: modelConfig.provider === 'custom-openai' && customOpenAIApiKey.trim() ? customOpenAIApiKey.trim() : null,
      maxTokens: modelConfig.provider === 'custom-openai' && customMaxTokens ? parseInt(customMaxTokens, 10) : null,
      temperature: modelConfig.provider === 'custom-openai' && customTemperature ? parseFloat(customTemperature) : null,
      topP: modelConfig.provider === 'custom-openai' && customTopP ? parseFloat(customTopP) : null,
      // For custom-openai, use the customOpenAIModel as the model field
      model: modelConfig.provider === 'custom-openai' ? customOpenAIModel.trim() : modelConfig.model,
    };

    // Persist confirmed model choice to per-provider cache
    if (updatedConfig.model) {
      const map = JSON.parse(localStorage.getItem('providerModelMap') || '{}');
      map[updatedConfig.provider] = updatedConfig.model;
      localStorage.setItem('providerModelMap', JSON.stringify(map));
    }

    // The parent emits 'model-config-updated' once the backend has saved it. From that event
    // ConfigContext takes the config and the key, so a failed save changes nothing.
    onSave(updatedConfig);
  };

  // Test custom OpenAI connection
  const testCustomOpenAIConnection = async () => {
    if (!customOpenAIEndpoint.trim() || !customOpenAIModel.trim()) {
      toast.error('Please enter endpoint URL and model name first');
      return;
    }

    setIsTestingConnection(true);
    try {
      const result = await invoke<{ status: string; message: string }>('api_test_custom_openai_connection', {
        endpoint: customOpenAIEndpoint.trim(),
        apiKey: customOpenAIApiKey.trim() || null,
        model: customOpenAIModel.trim(),
      });
      toast.success(result.message || 'Connection successful!');
    } catch (err) {
      toast.error(errorText(err));
    } finally {
      setIsTestingConnection(false);
    }
  };

  // Function to download recommended model
  const downloadRecommendedModel = async () => {
    const recommendedModel = RECOMMENDED_OLLAMA_MODEL;

    // Prevent duplicate downloads (defense in depth - backend also checks)
    if (isDownloading(recommendedModel)) {
      toast.info(`${recommendedModel} is already downloading`, {
        description: `Progress: ${Math.round(getProgress(recommendedModel) || 0)}%`
      });
      return;
    }

    try {
      const endpoint = ollamaEndpoint.trim() || null;

      // The download will be tracked by the global context via events
      // Progress toasts are shown automatically by OllamaDownloadContext
      await invoke('pull_ollama_model', {
        modelName: recommendedModel,
        endpoint
      });

      // Refresh the models list after successful download
      await fetchOllamaModels(true);

      // Note: Model is NOT auto-selected - user must explicitly choose it
      // This respects the database as the single source of truth
    } catch (err) {
      const errorMsg = errorText(err);
      console.error('Error downloading model:', err);

      // Check if Ollama is not installed and show appropriate error
      if (isOllamaNotInstalledError(errorMsg)) {
        toast.error('Ollama is not installed', {
          description: 'Please download and install Ollama before downloading models.',
          duration: 7000,
          action: {
            label: 'Download',
            onClick: openOllamaDownload
          }
        });
        // Update the installation status flag
        setOllamaNotInstalled(true);
      }
      // Other errors are handled by the context
    }
  };

  // Track previous downloading models to detect completions
  const previousDownloadingRef = useRef<Set<string>>(new Set());

  // Refresh models list when download completes
  useEffect(() => {
    const current = downloadingModels;
    const previous = previousDownloadingRef.current;

    // Check if any downloads completed (were in previous, not in current)
    for (const modelName of previous) {
      if (!current.has(modelName)) {
        // Download completed, refresh models list
        fetchOllamaModels(true);
        break; // Only refresh once even if multiple completed
      }
    }

    // Update ref for next comparison
    previousDownloadingRef.current = new Set(current);
  }, [downloadingModels]);

  // Filter Ollama models based on search query
  const filteredModels = models.filter((model) => {
    if (!searchQuery.trim()) return true;

    const query = searchQuery.toLowerCase();
    const isLoaded = modelConfig.model === model.name;
    const loadedText = isLoaded ? 'loaded' : '';

    return (
      model.name.toLowerCase().includes(query) ||
      model.size.toLowerCase().includes(query) ||
      loadedText.includes(query)
    );
  });

  const loadCustomServer = () => {
    invoke<any>('api_get_custom_openai_config').then((config) => {
      setLoadedServer({ hasKey: !!config?.apiKey });
      if (config) {
        setCustomOpenAIEndpoint(config.endpoint || '');
        setCustomOpenAIModel(config.model || '');
        setCustomOpenAIApiKey(config.apiKey || '');
        setCustomMaxTokens(config.maxTokens?.toString() || '');
        setCustomTemperature(config.temperature?.toString() || '');
        setCustomTopP(config.topP?.toString() || '');
      }
    }).catch((err) => {
      console.error('Failed to load custom OpenAI config:', err);
    });
  };

  // It could not be loaded while its key was not known
  const wasKeyHidden = useRef(isKeyHidden);
  useEffect(() => {
    if (wasKeyHidden.current && !isKeyHidden && modelConfig.provider === 'custom-openai') loadCustomServer();
    wasKeyHidden.current = isKeyHidden;
  }, [isKeyHidden, modelConfig.provider]);

  const changeProvider = (provider: ModelConfig['provider']) => {
    // Clear error state when switching providers
    setError('');

    // Save current provider's model to localStorage before switching
    const map = JSON.parse(localStorage.getItem('providerModelMap') || '{}');
    if (modelConfig.model) {
      map[modelConfig.provider] = modelConfig.model;
      localStorage.setItem('providerModelMap', JSON.stringify(map));
    }

    // Try to restore cached model for the new provider
    const savedModel = map[provider];
    const providerModels = modelOptions[provider];
    const defaultModel = providerModels && providerModels.length > 0
      ? providerModels[0]
      : '';
    const model = (savedModel && providerModels?.includes(savedModel))
      ? savedModel
      : defaultModel;

    setModelConfig({
      ...modelConfig,
      provider,
      model,
    });
    // API key is now synced automatically via useEffect watching providerApiKeys

    // Load custom OpenAI config when selected
    if (provider === 'custom-openai') loadCustomServer();
  };

  const isLoadingModels =
    (modelConfig.provider === 'openrouter' && isLoadingOpenRouter) ||
    (modelConfig.provider === 'ollama' && isLoadingOllama) ||
    isLoadingListed;
  const provider = PROVIDERS.find(({ value }) => value === modelConfig.provider);

  const isOtherModel = modelConfig.provider !== savedConfig.provider || modelConfig.model !== savedConfig.model;
  const differs = (shown: string | null, saved?: string | number | null) => (shown ?? '').trim() !== (saved ?? '').toString();
  const isChanged = isOtherModel
    || (requiresApiKey && differs(apiKey, providerApiKeys?.[modelConfig.provider as keyof typeof providerApiKeys]))
    || (modelConfig.provider === 'ollama' && differs(ollamaEndpoint, savedConfig.ollamaEndpoint))
    || (modelConfig.provider === 'custom-openai' && (
      differs(customOpenAIEndpoint, savedConfig.customOpenAIEndpoint)
      || differs(customOpenAIModel, savedConfig.customOpenAIModel)
      || differs(customOpenAIApiKey, savedConfig.customOpenAIApiKey)
      || differs(customMaxTokens, savedConfig.maxTokens)
      || differs(customTemperature, savedConfig.temperature)
      || differs(customTopP, savedConfig.topP)
    ));
  const savedModelName = savedConfig.provider === 'claude-code' ? claudeModelName(savedConfig.model) : savedConfig.model;
  const unsaved = isOtherModel && savedConfig.model ? `${savedModelName} is used until you save`
    : isChanged ? 'The changes are not saved yet'
      : null;

  return (
    <div className={layout === 'dialog' ? 'flex max-h-[calc(100vh-126px)] min-w-0 flex-col' : undefined}>
      <div className={cn('space-y-6', layout === 'dialog' && '-mx-5 min-h-0 flex-1 overflow-y-scroll pl-5 pr-2.5')}>
        <SettingsGroup title={layout === 'inline' ? 'Summary model' : undefined}>
          <SettingsRow label="Provider" htmlFor="summary-provider" description={provider?.about}>
            <Select
              value={modelConfig.provider}
              onValueChange={(value) => changeProvider(value as ModelConfig['provider'])}
            >
              <SelectTrigger id="summary-provider" className="w-56">
                <SelectValue placeholder="Select provider">{provider?.name}</SelectValue>
              </SelectTrigger>
              <SelectContent align="end">
                {PROVIDERS.map(({ value, name, about }) => (
                  <SelectItem key={value} value={value}>
                    <span className="block">{name}</span>
                    <span className="block text-xs text-ink-muted">{about}</span>
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </SettingsRow>

          {modelConfig.provider !== 'builtin-ai' && modelConfig.provider !== 'custom-openai' && (
            <SettingsRow
              label="Model"
              description={modelConfig.provider === 'openrouter' && openRouterError && (
                <span className="selectable text-danger-ink">{openRouterError}</span>
              )}
            >
              <SearchSelect
                label="Model"
                className="w-56"
                value={modelConfig.model}
                options={(modelOptions[modelConfig.provider] ?? []).map((model) => ({
                  value: model,
                  label: modelConfig.provider === 'claude-code' ? claudeModelName(model) : model,
                }))}
                onChange={(model) => setModelConfig((prev: ModelConfig) => ({ ...prev, model }))}
                placeholder="Select model"
                searchPlaceholder="Search models"
                empty="No models found"
                isLoading={isLoadingModels}
              />
            </SettingsRow>
          )}

          {modelConfig.provider === 'claude-code' && (
            <SettingsBlock><ClaudeCodeStatus /></SettingsBlock>
          )}

          {apiKeysStatus?.error && askForApiKeys && (
            <SettingsError message={keysProblem(apiKeysStatus)} error={apiKeysStatus.error} onRetry={askForApiKeys} />
          )}
          {isKeyHidden && !apiKeysStatus && <SettingsRow label="API key" description={WAITING_FOR_KEYS} />}

          {requiresApiKey && !isKeyHidden && (
            <SettingsRow label="API key" htmlFor="summary-api-key" description={apiKeysStatus ? keysPlace(apiKeysStatus, hasKey) : WAITING_FOR_KEYS}>
              <ApiKeyInput
                id="summary-api-key"
                value={apiKey || ''}
                onChange={setApiKey}
                isLocked={isApiKeyLocked}
                onLockedChange={setIsApiKeyLocked}
              />
            </SettingsRow>
          )}

          {modelConfig.provider === 'custom-openai' && !isKeyHidden && (
            <>
              <SettingsRow
                label="Endpoint URL"
                htmlFor="custom-endpoint"
                description="The base URL of the API"
              >
                <Input
                  id="custom-endpoint"
                  value={customOpenAIEndpoint}
                  onChange={(e) => setCustomOpenAIEndpoint(e.target.value)}
                  placeholder="http://localhost:8000/v1"
                  className="w-56"
                />
              </SettingsRow>
              <SettingsRow label="Model name" htmlFor="custom-model">
                <Input
                  id="custom-model"
                  value={customOpenAIModel}
                  onChange={(e) => setCustomOpenAIModel(e.target.value)}
                  placeholder="gpt-4, llama-3-70b, etc."
                  className="w-56"
                />
              </SettingsRow>
              <SettingsRow label="API key" htmlFor="custom-api-key" description={`Only if the server needs it.${apiKeysStatus ? ` ${keysPlace(apiKeysStatus, hasKey)}.` : ''}`}>
                <Input
                  id="custom-api-key"
                  type="password"
                  value={customOpenAIApiKey}
                  onChange={(e) => setCustomOpenAIApiKey(e.target.value)}
                  placeholder="Leave empty if not required"
                  className="w-56"
                />
              </SettingsRow>
              <Disclosure
                label="Advanced settings"
                isOpen={isCustomOpenAIAdvancedOpen}
                onToggle={() => setIsCustomOpenAIAdvancedOpen(!isCustomOpenAIAdvancedOpen)}
              />
              {isCustomOpenAIAdvancedOpen && (
                <>
                  <SettingsRow label="Max tokens" htmlFor="custom-max-tokens">
                    <Input
                      id="custom-max-tokens"
                      type="number"
                      value={customMaxTokens}
                      onChange={(e) => setCustomMaxTokens(e.target.value)}
                      placeholder="4096"
                      className="w-24"
                    />
                  </SettingsRow>
                  <SettingsRow label="Temperature" htmlFor="custom-temperature" description="From 0 to 2">
                    <Input
                      id="custom-temperature"
                      type="number"
                      step="0.1"
                      min="0"
                      max="2"
                      value={customTemperature}
                      onChange={(e) => setCustomTemperature(e.target.value)}
                      placeholder="0.7"
                      className="w-24"
                    />
                  </SettingsRow>
                  <SettingsRow label="Top P" htmlFor="custom-top-p" description="From 0 to 1">
                    <Input
                      id="custom-top-p"
                      type="number"
                      step="0.1"
                      min="0"
                      max="1"
                      value={customTopP}
                      onChange={(e) => setCustomTopP(e.target.value)}
                      placeholder="0.9"
                      className="w-24"
                    />
                  </SettingsRow>
                </>
              )}
              <SettingsRow label="Connection" description="Sends a short request to the server">
                <Button
                  type="button"
                  variant="outline"
                  onClick={testCustomOpenAIConnection}
                  disabled={isTestingConnection || !customOpenAIEndpoint.trim() || !customOpenAIModel.trim()}
                >
                  {isTestingConnection && <Loader2 className="animate-spin" />}
                  {isTestingConnection ? 'Testing...' : 'Test connection'}
                </Button>
              </SettingsRow>
            </>
          )}

          {modelConfig.provider === 'ollama' && (
            <>
              <Disclosure
                label="Custom endpoint"
                isOpen={!isEndpointSectionCollapsed}
                onToggle={() => setIsEndpointSectionCollapsed(!isEndpointSectionCollapsed)}
              />
              {!isEndpointSectionCollapsed && (
                <SettingsRow
                  label="Endpoint URL"
                  htmlFor="ollama-endpoint"
                  description={endpointValidationState === 'invalid'
                    ? <span className="text-danger-ink">Must start with http:// or https://</span>
                    : 'Leave empty to use Ollama on this computer'}
                >
                  <div className="relative w-56">
                    <Input
                      id="ollama-endpoint"
                      type="url"
                      value={ollamaEndpoint}
                      onChange={(e) => {
                        setOllamaEndpoint(e.target.value);
                        // Clear models and errors when endpoint changes to avoid showing stale data
                        if (e.target.value.trim() !== lastFetchedEndpoint.trim()) {
                          setModels([]);
                          setError(''); // Clear error state
                        }
                      }}
                      placeholder="http://localhost:11434"
                      aria-invalid={endpointValidationState === 'invalid'}
                      className={cn('pr-7', endpointValidationState === 'invalid' && 'border-danger-ink')}
                    />
                    {endpointValidationState === 'valid' && (
                      <CheckCircle2 className="absolute right-2 top-1/2 size-3.5 -translate-y-1/2 text-ok-ink" />
                    )}
                    {endpointValidationState === 'invalid' && (
                      <XCircle className="absolute right-2 top-1/2 size-3.5 -translate-y-1/2 text-danger-ink" />
                    )}
                  </div>
                </SettingsRow>
              )}
            </>
          )}
        </SettingsGroup>

        {modelConfig.provider === 'ollama' && (
          <ModelList
            title="Ollama models"
            description={lastFetchedEndpoint && models.length > 0 ? `From ${lastFetchedEndpoint}` : undefined}
            action={
              <div className="flex shrink-0 items-center gap-2">
                {models.length > 0 && (
                  <div className="relative w-40">
                    <Search aria-hidden="true" className="absolute left-2 top-1/2 size-3.5 -translate-y-1/2 text-ink-muted" />
                    <Input
                      type="search"
                      className="pl-7"
                      placeholder="Search models"
                      aria-label="Search models"
                      value={searchQuery}
                      onChange={(e) => setSearchQuery(e.target.value)}
                    />
                  </div>
                )}
                <Button type="button" variant="outline" onClick={() => fetchOllamaModels()} disabled={isLoadingOllama}>
                  Fetch models
                </Button>
              </div>
            }
            isLoading={isLoadingOllama}
            empty={ollamaEndpointChanged ? (
              'The endpoint has changed. Fetch its models before you save.'
            ) : ollamaNotInstalled ? (
              <div className="flex items-center gap-4">
                <p className="flex-1">
                  Ollama is not installed or not running. Install it, restart Meetily and fetch the models.
                </p>
                <Button size="sm" variant="secondary" onClick={openOllamaDownload}>
                  <ExternalLink /> Download Ollama
                </Button>
              </div>
            ) : error ? (
              <p className="flex gap-1.5 text-danger-ink">
                <AlertCircle aria-hidden="true" className="mt-0.5 size-3.5 shrink-0" />
                <span className="selectable min-w-0 [overflow-wrap:anywhere]">{error}</span>
              </p>
            ) : (
              `No models match "${searchQuery}"`
            )}
          >
            {ollamaEndpointChanged || ollamaNotInstalled || error ? null : models.length === 0 ? (
              <ModelRow
                name={RECOMMENDED_OLLAMA_MODEL}
                about="Ollama has no models yet. This one is small and good to start with."
                isRecommended
                size="~800 MB"
                status={isDownloading(RECOMMENDED_OLLAMA_MODEL)
                  ? { Downloading: { progress: getProgress(RECOMMENDED_OLLAMA_MODEL) ?? 0 } }
                  : 'Missing'}
                isSelected={false}
                onDownload={downloadRecommendedModel}
              />
            ) : (
              filteredModels.map((model) => (
                <ModelRow
                  key={model.id}
                  name={model.name}
                  size={model.size}
                  status={isDownloading(model.name)
                    ? { Downloading: { progress: getProgress(model.name) ?? 0 } }
                    : 'Available'}
                  isSelected={modelConfig.model === model.name}
                  isDraft
                  onSelect={() => setModelConfig((prev: ModelConfig) => ({ ...prev, model: model.name }))}
                />
              ))
            )}
          </ModelList>
        )}

        {modelConfig.provider === 'builtin-ai' && (
          <BuiltInModelManager
            selectedModel={modelConfig.model}
            onModelSelect={(model) =>
              // Its list can arrive after the user has moved on to another provider
              setModelConfig((prev) => (prev.provider === 'builtin-ai' ? { ...prev, model } : prev))
            }
          />
        )}
      </div>

      {/* In view after a choice, also under a long list: the choice is not applied without it */}
      <div
        className={cn(
          'flex items-center justify-end gap-3',
          layout === 'dialog' ? 'pt-4' : 'bg-modal py-3',
          layout === 'inline' && isChanged && 'sticky -bottom-6',
        )}
      >
        <p className="min-w-0 truncate text-xs text-ink-muted">
          {missing ?? unsaved}
        </p>
        <Button onClick={handleSave} disabled={missing !== null}>Save</Button>
      </div>
    </div>
  );
}

/** A row that shows or hides the rows after it. */
function Disclosure({ label, isOpen, onToggle }: { label: string; isOpen: boolean; onToggle: () => void }) {
  return (
    <div>
      <button
        type="button"
        aria-expanded={isOpen}
        onClick={onToggle}
        className="flex min-h-[46px] w-full items-center gap-1.5 rounded-md text-left text-sm text-ink-muted hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring"
      >
        <ChevronRight aria-hidden="true" className={cn('size-3.5 transition-transform', isOpen && 'rotate-90')} />
        {label}
      </button>
    </div>
  );
}
