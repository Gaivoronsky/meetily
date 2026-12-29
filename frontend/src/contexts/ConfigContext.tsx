'use client';

import { CLAUDE_CODE_MODELS } from '@/components/ClaudeCodeStatus';
import React, { createContext, useContext, useState, useEffect, useCallback, useMemo, ReactNode, useRef } from 'react';
import { TranscriptModelProps } from '@/components/TranscriptSettings';
import { SelectedDevices } from '@/components/DeviceSelection';
import { configService, ModelConfig } from '@/services/configService';
import { invoke } from '@tauri-apps/api/core';
import { type ApiKeysStatus } from '@/lib/apiKeys';
import { listen } from '@tauri-apps/api/event';
import Analytics from '@/lib/analytics';
import { keepCompanyChoice, readCompanyChoice } from '@/lib/companyAfterRecording';
import { toast } from 'sonner';
import { BetaFeatures, BetaFeatureKey, loadBetaFeatures, saveBetaFeatures } from '@/types/betaFeatures';

export interface OllamaModel {
  name: string;
  id: string;
  size: string;
  modified: string;
}

export interface StorageLocations {
  database: string;
  models: string;
  recordings: string;
}

export interface NotificationSettings {
  recording_notifications: boolean;
  time_based_reminders: boolean;
  meeting_reminders: boolean;
  respect_do_not_disturb: boolean;
  notification_sound: boolean;
  system_permission_granted: boolean;
  consent_given: boolean;
  manual_dnd_mode: boolean;
  notification_preferences: {
    show_recording_started: boolean;
    show_recording_stopped: boolean;
    show_recording_paused: boolean;
    show_recording_resumed: boolean;
    show_transcription_complete: boolean;
    show_meeting_reminders: boolean;
    show_system_errors: boolean;
    meeting_reminder_minutes: number[];
  };
}

interface ConfigContextType {
  // Model configuration
  modelConfig: ModelConfig;
  setModelConfig: (config: ModelConfig | ((prev: ModelConfig) => ModelConfig)) => void;
  isModelConfigLoading: boolean;
  /** Without it `modelConfig` is only a proposal */
  isModelConfigSaved: boolean;

  // Transcript model configuration
  transcriptModelConfig: TranscriptModelProps;
  setTranscriptModelConfig: (config: TranscriptModelProps | ((prev: TranscriptModelProps) => TranscriptModelProps)) => void;

  // Device configuration
  selectedDevices: SelectedDevices;
  setSelectedDevices: (devices: SelectedDevices) => void;

  // Language preference
  selectedLanguage: string;
  setSelectedLanguage: (lang: string) => void;

  // UI preferences
  showConfidenceIndicator: boolean;
  toggleConfidenceIndicator: (checked: boolean) => void;

  // Beta features
  betaFeatures: BetaFeatures;
  toggleBetaFeature: (featureKey: BetaFeatureKey, enabled: boolean) => void;

  // Ollama models
  models: OllamaModel[];
  modelOptions: Record<ModelConfig['provider'], string[]>;
  error: string;

  // Summary configuration
  isAutoSummary: boolean;
  toggleIsAutoSummary: (checked: boolean) => void;
  /** Without automatic summaries: the summary of a meeting that was continued is still written again */
  rewritesContinued: boolean;
  setRewritesContinued: (enabled: boolean) => void;

  // Speakers
  identifySpeakersAfterRecording: boolean;
  setIdentifySpeakersAfterRecording: (enabled: boolean) => void;
  /** The voice model of a company that gets the sound of every meeting and writes it, see lib/companyAfterRecording. Usually null */
  companyAfterRecording: string | null;
  setCompanyAfterRecording: (model: string | null) => void;

  /** The sidebar has an entry for Settings > Models */
  isModelsInSidebar: boolean;
  setIsModelsInSidebar: (enabled: boolean) => void;

  // Provider-specific API keys
  providerApiKeys: {
    claude: string | null;
    groq: string | null;
    openai: string | null;
    openrouter: string | null;
    gemini: string | null;
    grok: string | null;
  };
  updateProviderApiKey: (provider: string, apiKey: string | null) => void;
  /** Null while macOS has no answer yet, so that a key that is not known does not look like none */
  apiKeysStatus: ApiKeysStatus | null;
  /** Lets macOS ask for the keys again */
  askForApiKeys: () => Promise<void>;
  /** After a key was saved somewhere else. This asks for nothing that was refused. */
  refreshApiKeys: () => Promise<void>;

  // Preference settings (lazy loaded)
  notificationSettings: NotificationSettings | null;
  storageLocations: StorageLocations | null;
  isLoadingPreferences: boolean;
  loadPreferences: () => Promise<void>;
  updateNotificationSettings: (settings: NotificationSettings) => Promise<void>;
}

const ConfigContext = createContext<ConfigContextType | undefined>(undefined);


export function ConfigProvider({ children }: { children: ReactNode }) {
  // Model configuration state
  const [modelConfig, setModelConfig] = useState<ModelConfig>({
    provider: 'ollama',
    model: 'llama3.2:latest',
    whisperModel: 'large-v3',
    ollamaEndpoint: null
  });
  const [isModelConfigLoading, setIsModelConfigLoading] = useState(true);
  const [isModelConfigSaved, setIsModelConfigSaved] = useState(false);


  // Transcript model configuration state
  const [transcriptModelConfig, setTranscriptModelConfig] = useState<TranscriptModelProps>({
    provider: 'parakeet',
    model: 'parakeet-tdt-0.6b-v3-int8',
    apiKey: null
  });

  // Provider-specific API keys (loaded once at startup)
  const [providerApiKeys, setProviderApiKeys] = useState<{
    claude: string | null;
    groq: string | null;
    openai: string | null;
    openrouter: string | null;
    gemini: string | null;
    grok: string | null;
  }>({
    claude: null,
    groq: null,
    openai: null,
    openrouter: null,
    gemini: null,
    grok: null,
  });
  const [apiKeysStatus, setApiKeysStatus] = useState<ApiKeysStatus | null>(null);

  // Ollama models list and error state
  const [models, setModels] = useState<OllamaModel[]>([]);
  const [error, setError] = useState<string>('');

  // Device configuration state
  const [selectedDevices, setSelectedDevices] = useState<SelectedDevices>({
    micDevice: null,
    systemDevice: null
  });

  // Language preference state
  const [selectedLanguage, setSelectedLanguage] = useState<string>(() => {
    if (typeof window !== 'undefined') {
      const saved = localStorage.getItem('primaryLanguage');
      return saved || 'auto';
    }
    return 'auto';
  });

  // UI preferences state
  const [showConfidenceIndicator, setShowConfidenceIndicator] = useState<boolean>(() => {
    if (typeof window !== 'undefined') {
      const saved = localStorage.getItem('showConfidenceIndicator');
      return saved !== null ? saved === 'true' : true;
    }
    return true;
  });

  // Summary configs
  const [isAutoSummary, setisAutoSummary] = useState<boolean>(() => {
    if (typeof window !== 'undefined') {
      const saved = localStorage.getItem('isAutoSummary');
      return saved !== null ? saved === 'true' : false
    }
    return false;
  });

  const [rewritesContinued, setRewrites] = useState<boolean>(() => (
    typeof window !== 'undefined' && localStorage.getItem('rewritesContinuedSummaries') === 'true'
  ));

  const [identifySpeakersAfterRecording, setIdentifySpeakers] = useState<boolean>(() => (
    typeof window !== 'undefined' && localStorage.getItem('identifySpeakersAfterRecording') === 'true'
  ));

  const [companyAfterRecording, setCompany] = useState<string | null>(() => (typeof window !== 'undefined' ? readCompanyChoice() : null));

  const [isModelsInSidebar, setModelsInSidebar] = useState<boolean>(() => (
    typeof window !== 'undefined' && localStorage.getItem('isModelsInSidebar') === 'true'
  ));

  // Beta features state (localStorage)
  const [betaFeatures, setBetaFeatures] = useState<BetaFeatures>(() => {
    return loadBetaFeatures();
  });

  // Preference settings state (lazy loaded)
  const [notificationSettings, setNotificationSettings] = useState<NotificationSettings | null>(null);
  const [storageLocations, setStorageLocations] = useState<StorageLocations | null>(null);
  const [isLoadingPreferences, setIsLoadingPreferences] = useState(false);
  const preferencesLoadedRef = useRef(false);
  const isLoadingRef = useRef(false);

  // Load Ollama models (uses saved endpoint, re-runs when endpoint changes after config load)
  useEffect(() => {
    const loadModels = async () => {
      try {
        const endpoint = modelConfig.ollamaEndpoint || null;
        const modelList = await invoke<OllamaModel[]>('get_ollama_models', { endpoint });
        setModels(modelList);
        setError('');
      } catch (err) {
        setError(err instanceof Error ? err.message : 'Failed to load Ollama models');
        console.error('Error loading models:', err);
      }
    };
    loadModels();
  }, [modelConfig.ollamaEndpoint]);

  // Load transcript configuration on mount
  useEffect(() => {
    const loadTranscriptConfig = async () => {
      try {
        const config = await configService.getTranscriptConfig();
        if (config) {
          console.log('[ConfigContext] Loaded saved transcript config:', config.provider, config.model);
          setTranscriptModelConfig({
            provider: config.provider || 'parakeet',
            model: config.model || 'parakeet-tdt-0.6b-v3-int8',
            apiKey: config.apiKey || null
          });
        }
      } catch (error) {
        console.error('[ConfigContext] Failed to load transcript config:', error);
      }
    };
    loadTranscriptConfig();
  }, []);

  // Sync language preference to Rust on mount (fixes startup desync bug)
  useEffect(() => {
    if (selectedLanguage) {
      invoke('set_language_preference', { language: selectedLanguage })
        .then(() => {
          console.log('[ConfigContext] Synced language preference to Rust on startup:', selectedLanguage);
        })
        .catch(err => {
          console.error('[ConfigContext] Failed to sync language preference to Rust on startup:', err);
        });
    }
  }, []); 

  // Load model configuration on mount. The key of a custom server comes with it, so it is loaded again when the keys are
  // known at last.
  const needsServer = modelConfig.provider === 'custom-openai' && !modelConfig.customOpenAIEndpoint
    && apiKeysStatus !== null && !apiKeysStatus.error;
  const hasLoadedModelConfig = useRef(false);
  useEffect(() => {
    if (hasLoadedModelConfig.current && !needsServer) return;
    hasLoadedModelConfig.current = true;
    const fetchModelConfig = async () => {
      try {
        const data = await configService.getModelConfig();
        if (data && data.provider) {
          // At once: the server below can wait for an answer to macOS, and until then this would look like another model
          setModelConfig(prev => ({
            ...prev,
            provider: data.provider,
            model: data.model || prev.model,
            whisperModel: data.whisperModel || prev.whisperModel,
            // A mode of dictation can use Ollama too
            ollamaEndpoint: data.ollamaEndpoint,
          }));
          setIsModelConfigSaved(true);

          // Seed per-provider model cache from DB
          if (data.model) {
            const map = JSON.parse(localStorage.getItem('providerModelMap') || '{}');
            map[data.provider] = data.model;
            localStorage.setItem('providerModelMap', JSON.stringify(map));
          }

          // If provider is custom-openai, fetch the additional config
          if (data.provider === 'custom-openai') {
            try {
              const customConfig = await configService.getCustomOpenAIConfig();
              if (customConfig) {
                // Merge custom config fields into modelConfig
                console.log('[ConfigContext] Loading custom OpenAI config:', {
                  endpoint: customConfig.endpoint,
                  model: customConfig.model,
                });
                const resolvedModel = customConfig.model || data.model || '';
                // Not if the user has saved something else meanwhile
                setModelConfig(prev => (prev.provider !== data.provider || prev.customOpenAIEndpoint ? prev : {
                  ...prev,
                  model: resolvedModel || prev.model,
                  customOpenAIEndpoint: customConfig.endpoint,
                  customOpenAIModel: customConfig.model,
                  customOpenAIApiKey: customConfig.apiKey,
                  maxTokens: customConfig.maxTokens,
                  temperature: customConfig.temperature,
                  topP: customConfig.topP,
                }));

                // Seed per-provider model cache from DB
                if (resolvedModel) {
                  const map = JSON.parse(localStorage.getItem('providerModelMap') || '{}');
                  map[data.provider] = resolvedModel;
                  localStorage.setItem('providerModelMap', JSON.stringify(map));
                }
              }
            } catch (err) {
              console.error('[ConfigContext] Failed to fetch custom OpenAI config:', err);
            }
          }
        }
      } catch (error) {
        console.error('Failed to fetch saved model config in ConfigContext:', error);
      } finally {
        setIsModelConfigLoading(false);
      }
    };
    fetchModelConfig();
  }, [needsServer]);

  // Load all provider API keys on mount
  const loadApiKeys = useCallback(async (again: boolean) => {
    const status = await invoke<ApiKeysStatus>('check_api_keys', { again })
      .catch((error): ApiKeysStatus => ({ place: 'keychain', error: String(error) }));
    const providers = ['claude', 'groq', 'openai', 'openrouter', 'gemini', 'grok'];
    const keys = await Promise.all(
      providers.map(p =>
        invoke<string>('api_get_api_key', { provider: p })
          .catch(() => null) // The status tells why
      )
    );

    setProviderApiKeys({
      claude: keys[0],
      groq: keys[1],
      openai: keys[2],
      openrouter: keys[3],
      gemini: keys[4],
      grok: keys[5],
    });
    setApiKeysStatus(status);
  }, []);
  const refreshApiKeys = useCallback(() => loadApiKeys(false), [loadApiKeys]);
  useEffect(() => { void refreshApiKeys(); }, [refreshApiKeys]);
  const askForApiKeys = useCallback(async () => {
    setApiKeysStatus(null);
    await loadApiKeys(true);
  }, [loadApiKeys]);

  // Listen for model config updates from other components
  useEffect(() => {
    const setupListener = async () => {
      const { listen } = await import('@tauri-apps/api/event');
      const unlisten = await listen<ModelConfig>('model-config-updated', (event) => {
        console.log('[ConfigContext] Received model-config-updated event:', event.payload.provider, event.payload.model);
        setModelConfig(event.payload);
        setIsModelConfigSaved(true);

        // Update provider-specific key when config changes
        if (event.payload.apiKey && event.payload.provider !== 'custom-openai') {
          updateProviderApiKey(event.payload.provider, event.payload.apiKey);
        }
        // To save a key, macOS had to let Meetily read the others too
        void refreshApiKeys();
      });
      return unlisten;
    };

    let cleanup: (() => void) | undefined;
    setupListener().then(fn => cleanup = fn);

    return () => {
      cleanup?.();
    };
  }, []);

  // Load device preferences on mount
  useEffect(() => {
    const loadDevicePreferences = async (isChanged: boolean) => {
      try {
        const prefs = await configService.getRecordingPreferences();
        if (prefs && (isChanged || prefs.preferred_mic_device || prefs.preferred_system_device)) {
          setSelectedDevices({
            micDevice: prefs.preferred_mic_device,
            systemDevice: prefs.preferred_system_device
          });
          console.log('Loaded device preferences:', prefs);
        }
        if (prefs && isChanged) setStorageLocations((known) => known && { ...known, recordings: prefs.save_folder });
      } catch (error) {
        console.error('Failed to load device preferences:', error);
        toast.error('Could not load saved recording devices', { description: String(error) });
      }
    };
    loadDevicePreferences(false);
    // The menu bar changes the microphone too, and the settings the folder
    const listening = listen('recording-preferences-changed', () => loadDevicePreferences(true));
    return () => { void listening.then((stop) => stop()); };
  }, []);

  // Calculate model options based on available models
  const modelOptions: Record<ModelConfig['provider'], string[]> = {
    ollama: models.map(model => model.name),
    claude: ['claude-3-5-sonnet-latest'],
    groq: ['llama-3.3-70b-versatile'],
    openrouter: [],
    gemini: [],
    grok: [],
    openai: ['gpt-4', 'gpt-4-turbo', 'gpt-3.5-turbo'],
    'builtin-ai': [],
    'claude-code': CLAUDE_CODE_MODELS,
    'custom-openai': [],
  };

  // Toggle confidence indicator with localStorage persistence
  const toggleConfidenceIndicator = useCallback((checked: boolean) => {
    setShowConfidenceIndicator(checked);
    if (typeof window !== 'undefined') {
      localStorage.setItem('showConfidenceIndicator', checked.toString());
    }
    // Trigger a custom event to notify other components
    window.dispatchEvent(new CustomEvent('confidenceIndicatorChanged', { detail: checked }));
  }, []);

  const toggleIsAutoSummary = useCallback((checked: boolean) => {
    setisAutoSummary(checked);
    if (typeof window !== 'undefined') {
      localStorage.setItem('isAutoSummary', checked.toString());
    }
  }, [])

  const setRewritesContinued = useCallback((enabled: boolean) => {
    setRewrites(enabled);
    localStorage.setItem('rewritesContinuedSummaries', enabled.toString());
  }, []);

  const setIdentifySpeakersAfterRecording = useCallback((enabled: boolean) => {
    setIdentifySpeakers(enabled);
    localStorage.setItem('identifySpeakersAfterRecording', enabled.toString());
  }, []);

  const setCompanyAfterRecording = useCallback((model: string | null) => {
    setCompany(model);
    keepCompanyChoice(model);
  }, []);

  const setIsModelsInSidebar = useCallback((enabled: boolean) => {
    setModelsInSidebar(enabled);
    localStorage.setItem('isModelsInSidebar', enabled.toString());
  }, []);

  // Toggle beta feature with localStorage persistence and analytics
  const toggleBetaFeature = useCallback((featureKey: BetaFeatureKey, enabled: boolean) => {
    setBetaFeatures(prev => {
      const updated = { ...prev, [featureKey]: enabled };
      saveBetaFeatures(updated);

      // Track analytics with specific feature
      Analytics.track('beta_feature_toggled', {
        feature: featureKey,
        enabled: enabled.toString(),
      }).catch(err => console.error('Failed to track beta feature toggle:', err));

      return updated;
    });
  }, []);

  // Update individual provider API key
  const updateProviderApiKey = useCallback((provider: string, apiKey: string | null) => {
    setProviderApiKeys(prev => ({ ...prev, [provider]: apiKey }));
  }, []);

  // Lazy load preference settings (only loads if not already cached)
  const loadPreferences = useCallback(async () => {
    // If already loaded, don't reload
    if (preferencesLoadedRef.current) {
      return;
    }

    // If currently loading, don't start another load
    if (isLoadingRef.current) {
      return;
    }

    isLoadingRef.current = true;
    setIsLoadingPreferences(true);
    try {
      // Load notification settings from backend
      let settings: NotificationSettings | null = null;
      try {
        settings = await invoke<NotificationSettings>('get_notification_settings');
        setNotificationSettings(settings);
      } catch (notifError) {
        console.error('[ConfigContext] Failed to load notification settings:', notifError);
        // Use default values if notification settings fail to load
        setNotificationSettings(null);
      }

      // Load storage locations
      const [dbDir, modelsDir, recordingsDir] = await Promise.all([
        invoke<string>('get_database_directory'),
        invoke<string>('whisper_get_models_directory'),
        invoke<{ save_folder: string }>('get_recording_preferences').then(({ save_folder }) => save_folder)
      ]);

      setStorageLocations({
        database: dbDir,
        models: modelsDir,
        recordings: recordingsDir
      });

      // Loaded again the next time if a part is missing
      preferencesLoadedRef.current = settings !== null;
    } catch (error) {
      console.error('[ConfigContext] Failed to load preferences:', error);
    } finally {
      isLoadingRef.current = false;
      setIsLoadingPreferences(false);
    }
  }, []);

  // Update notification settings
  const updateNotificationSettings = useCallback(async (settings: NotificationSettings) => {
    try {
      await invoke('set_notification_settings', { settings });
      setNotificationSettings(settings);
    } catch (error) {
      console.error('[ConfigContext] Failed to update notification settings:', error);
      throw error; // Re-throw so component can handle error
    }
  }, []);

  // Wrapper for setSelectedLanguage that persists to localStorage and syncs to Rust
  const handleSetSelectedLanguage = useCallback((lang: string) => {
    setSelectedLanguage(lang);
    if (typeof window !== 'undefined') {
      localStorage.setItem('primaryLanguage', lang);
    }
    // Sync with Rust in-memory state for live recording
    invoke('set_language_preference', { language: lang }).catch(err =>
      console.error('Failed to sync language preference to Rust:', err)
    );
  }, []);

  const value: ConfigContextType = useMemo(() => ({
    modelConfig,
    setModelConfig,
    isModelConfigLoading,
    isModelConfigSaved,
    isAutoSummary,
    toggleIsAutoSummary,
    rewritesContinued,
    setRewritesContinued,
    identifySpeakersAfterRecording,
    setIdentifySpeakersAfterRecording,
    companyAfterRecording,
    setCompanyAfterRecording,
    isModelsInSidebar,
    setIsModelsInSidebar,
    providerApiKeys,
    updateProviderApiKey,
    apiKeysStatus,
    askForApiKeys,
    refreshApiKeys,
    transcriptModelConfig,
    setTranscriptModelConfig,
    selectedDevices,
    setSelectedDevices,
    selectedLanguage,
    setSelectedLanguage: handleSetSelectedLanguage,
    showConfidenceIndicator,
    toggleConfidenceIndicator,
    betaFeatures,
    toggleBetaFeature,
    models,
    modelOptions,
    error,
    notificationSettings,
    storageLocations,
    isLoadingPreferences,
    loadPreferences,
    updateNotificationSettings,
  }), [
    modelConfig,
    isModelConfigLoading,
    isModelConfigSaved,
    isAutoSummary,
    toggleIsAutoSummary,
    rewritesContinued,
    setRewritesContinued,
    identifySpeakersAfterRecording,
    setIdentifySpeakersAfterRecording,
    companyAfterRecording,
    setCompanyAfterRecording,
    isModelsInSidebar,
    setIsModelsInSidebar,
    providerApiKeys,
    updateProviderApiKey,
    apiKeysStatus,
    askForApiKeys,
    refreshApiKeys,
    transcriptModelConfig,
    selectedDevices,
    selectedLanguage,
    handleSetSelectedLanguage,
    showConfidenceIndicator,
    toggleConfidenceIndicator,
    betaFeatures,
    toggleBetaFeature,
    models,
    modelOptions,
    error,
    notificationSettings,
    storageLocations,
    isLoadingPreferences,
    loadPreferences,
    updateNotificationSettings,
  ]);

  return (
    <ConfigContext.Provider value={value}>
      {children}
    </ConfigContext.Provider>
  );
}

export function useConfig() {
  const context = useContext(ConfigContext);
  if (context === undefined) {
    throw new Error('useConfig must be used within a ConfigProvider');
  }
  return context;
}
