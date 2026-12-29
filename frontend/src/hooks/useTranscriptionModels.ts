import { useState, useCallback, useRef } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { CohereAPI } from '@/lib/cohere';
import { TinyAsrAPI } from '@/lib/tinyasr';

export interface RawModelInfo {
  name: string;
  size_mb: number;
  status: 'Available' | 'Missing' | { Downloading: { progress: number } } | { Error: string };
}

export interface ModelOption {
  /** 'company': a voice model that gets the sound, with the user's own key */
  provider: 'whisper' | 'parakeet' | 'tinyasr' | 'cohere' | 'company';
  name: string;
  displayName: string;
  /** Null for the model of a company */
  size_mb: number | null;
  /** Set for engines whose models support only some languages */
  languages?: string[];
}

interface TranscriptModelConfig {
  provider?: string;
  model?: string;
}

/**
 * Custom hook for fetching and managing transcription models (Whisper, Parakeet, TinyASR and Cohere).
 *
 * This hook centralizes the model fetching logic that was previously duplicated
 * in ImportAudioDialog and RetranscribeDialog components.
 *
 * @param transcriptModelConfig - User's saved model configuration from context
 * @returns Object containing available models, selected model key, loading state, and fetch function
 */
export function useTranscriptionModels(transcriptModelConfig: TranscriptModelConfig | undefined) {
  const [availableModels, setAvailableModels] = useState<ModelOption[]>([]);
  const [selectedModelKey, setSelectedModelKey] = useState<string>('');
  const [loadingModels, setLoadingModels] = useState(false);
  // Track whether the user has manually changed the model selection
  const userSelectedRef = useRef(false);

  // Wrap setSelectedModelKey to track user-initiated changes
  const setSelectedModelKeyWithTracking = useCallback((key: string) => {
    userSelectedRef.current = true;
    setSelectedModelKey(key);
  }, []);

  const fetchModels = useCallback(async () => {
    setLoadingModels(true);
    const allModels: ModelOption[] = [];

    // Fetch Whisper models
    try {
      const whisperModels = await invoke<RawModelInfo[]>('whisper_get_available_models');
      const availableWhisper = whisperModels
        .filter((m) => m.status === 'Available')
        .map((m) => ({
          provider: 'whisper' as const,
          name: m.name,
          displayName: `🏠 Whisper: ${m.name}`,
          size_mb: m.size_mb,
        }));
      allModels.push(...availableWhisper);
    } catch (err) {
      console.error('Failed to fetch Whisper models:', err);
    }

    // Fetch Parakeet models
    try {
      const parakeetModels = await invoke<RawModelInfo[]>('parakeet_get_available_models');
      const availableParakeet = parakeetModels
        .filter((m) => m.status === 'Available')
        .map((m) => ({
          provider: 'parakeet' as const,
          name: m.name,
          displayName: `⚡ Parakeet: ${m.name}`,
          size_mb: m.size_mb,
        }));
      allModels.push(...availableParakeet);
    } catch (err) {
      console.error('Failed to fetch Parakeet models:', err);
    }

    // Fetch TinyASR models
    try {
      const tinyAsrModels = await TinyAsrAPI.getAvailableModels();
      const availableTinyAsr = tinyAsrModels
        .filter((m) => m.status === 'Available')
        .map((m) => ({
          provider: 'tinyasr' as const,
          name: m.name,
          displayName: `🪶 TinyASR: ${m.title}`,
          size_mb: m.size_mb,
          languages: m.languages,
        }));
      allModels.push(...availableTinyAsr);
    } catch (err) {
      console.error('Failed to fetch TinyASR models:', err);
    }

    // Fetch Cohere models
    try {
      const cohereModels = await CohereAPI.getAvailableModels();
      const availableCohere = cohereModels
        .filter((m) => m.status === 'Available')
        .map((m) => ({
          provider: 'cohere' as const,
          name: m.name,
          displayName: m.title,
          size_mb: m.size_mb,
          languages: m.languages,
        }));
      allModels.push(...availableCohere);
    } catch (err) {
      console.error('Failed to fetch Cohere models:', err);
    }

    setAvailableModels(allModels);

    // Set default model based on user's saved configuration
    const configuredProvider = transcriptModelConfig?.provider || '';
    const configuredModel = transcriptModelConfig?.model || '';

    // Try to match the configured model
    // Note: 'localWhisper' in config maps to 'whisper' provider in model list
    const configuredMatch = allModels.find(
      (m) =>
        (configuredProvider === 'localWhisper' && m.provider === 'whisper' && m.name === configuredModel) ||
        (configuredProvider === 'parakeet' && m.provider === 'parakeet' && m.name === configuredModel) ||
        (configuredProvider === 'tinyasr' && m.provider === 'tinyasr' && m.name === configuredModel) ||
        (configuredProvider === 'cohere' && m.provider === 'cohere' && m.name === configuredModel)
    );

    // Only set default model if user hasn't manually selected one
    if (!userSelectedRef.current) {
      if (configuredMatch) {
        // Use the configured model if available
        setSelectedModelKey(`${configuredMatch.provider}:${configuredMatch.name}`);
      } else if (allModels.length > 0) {
        // Fall back to first available model
        setSelectedModelKey(`${allModels[0].provider}:${allModels[0].name}`);
      }
    }

    setLoadingModels(false);
  }, [transcriptModelConfig]);

  // Reset user selection tracking (call when dialog opens fresh)
  const resetSelection = useCallback(() => {
    userSelectedRef.current = false;
  }, []);

  return {
    availableModels,
    selectedModelKey,
    setSelectedModelKey: setSelectedModelKeyWithTracking,
    loadingModels,
    fetchModels,
    resetSelection,
  };
}
