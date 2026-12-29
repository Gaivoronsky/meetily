import { useState, useEffect } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from './ui/select';
import { SettingsError, SettingsGroup, SettingsRow } from './ui/settings-group';
import { useConfig } from '@/contexts/ConfigContext';
import { keysPlace } from '@/lib/apiKeys';
import { COHERE_LANGUAGES_NOTE } from '@/lib/cohere';
import { useRecordingState } from '@/contexts/RecordingStateContext';
import { ApiKeyInput } from './ApiKeyInput';
import { LanguageSelection } from './LanguageSelection';
import { ModelManager } from './WhisperModelManager';
import { ParakeetModelManager } from './ParakeetModelManager';
import { TinyAsrModelManager } from './TinyAsrModelManager';
import { CohereModelManager } from './CohereModelManager';

export interface TranscriptModelProps {
    provider: 'localWhisper' | 'parakeet' | 'tinyasr' | 'cohere' | 'deepgram' | 'elevenLabs' | 'groq' | 'openai';
    model: string;
    apiKey?: string | null;
}

/** Engines that run on this device and need no API key */
const LOCAL_ENGINES: Array<{ provider: TranscriptModelProps['provider']; name: string; about: string }> = [
    { provider: 'parakeet', name: 'Parakeet', about: 'Recommended. Real time and accurate.' },
    { provider: 'localWhisper', name: 'Whisper', about: 'High accuracy. You can set the language.' },
    { provider: 'tinyasr', name: 'TinyASR', about: 'The smallest models, 75 languages.' },
    { provider: 'cohere', name: 'Cohere', about: `${COHERE_LANGUAGES_NOTE}. You can set the language.` },
];
const isLocal = (provider: TranscriptModelProps['provider']) => LOCAL_ENGINES.some((engine) => engine.provider === provider);

export interface TranscriptSettingsProps {
    transcriptModelConfig: TranscriptModelProps;
    setTranscriptModelConfig: (config: TranscriptModelProps) => void;
    onModelSelect?: () => void;
}

export function TranscriptSettings({ transcriptModelConfig, setTranscriptModelConfig, onModelSelect }: TranscriptSettingsProps) {
    const [apiKey, setApiKey] = useState<string | null>(transcriptModelConfig.apiKey || null);
    const [isApiKeyLocked, setIsApiKeyLocked] = useState<boolean>(true);
    const [apiKeyError, setApiKeyError] = useState<string | null>(null);
    const [uiProvider, setUiProvider] = useState<TranscriptModelProps['provider']>(transcriptModelConfig.provider);
    const { selectedLanguage, apiKeysStatus, askForApiKeys } = useConfig();
    const { isRecording } = useRecordingState();

    // Sync uiProvider when backend config changes (e.g., after model selection or initial load)
    useEffect(() => {
        setUiProvider(transcriptModelConfig.provider);
    }, [transcriptModelConfig.provider]);

    useEffect(() => {
        if (isLocal(transcriptModelConfig.provider)) {
            setApiKey(null);
        } else {
            fetchApiKey(transcriptModelConfig.provider);
        }
    }, [transcriptModelConfig.provider]);

    const fetchApiKey = async (provider: string) => {
        try {
            const data = await invoke('api_get_transcript_api_key', { provider }) as string;
            setApiKey(data || '');
            setApiKeyError(null);
        } catch (err) {
            console.error('Error fetching API key:', err);
            setApiKey(null);
            setApiKeyError(String(err));
        }
    };
    const modelOptions = {
        localWhisper: [], // Model selection handled by ModelManager component
        parakeet: [], // Model selection handled by ParakeetModelManager component
        tinyasr: [], // Model selection handled by TinyAsrModelManager component
        cohere: [], // Model selection handled by CohereModelManager component
        deepgram: ['nova-2-phonecall'],
        elevenLabs: ['eleven_multilingual_v2'],
        groq: ['llama-3.3-70b-versatile'],
        openai: ['gpt-4o'],
    };
    const requiresApiKey = transcriptModelConfig.provider === 'deepgram' || transcriptModelConfig.provider === 'elevenLabs' || transcriptModelConfig.provider === 'openai' || transcriptModelConfig.provider === 'groq';

    const handleWhisperModelSelect = (modelName: string) => {
        // Always update config when model is selected, regardless of current provider
        // This ensures the model is set when user switches back
        setTranscriptModelConfig({
            ...transcriptModelConfig,
            provider: 'localWhisper', // Ensure provider is set correctly
            model: modelName
        });
        // Close modal after selection
        if (onModelSelect) {
            onModelSelect();
        }
    };

    const handleParakeetModelSelect = (modelName: string) => {
        // Always update config when model is selected, regardless of current provider
        // This ensures the model is set when user switches back
        setTranscriptModelConfig({
            ...transcriptModelConfig,
            provider: 'parakeet', // Ensure provider is set correctly
            model: modelName
        });
        // Close modal after selection
        if (onModelSelect) {
            onModelSelect();
        }
    };

    const handleTinyAsrModelSelect = (modelName: string) => {
        setTranscriptModelConfig({
            ...transcriptModelConfig,
            provider: 'tinyasr',
            model: modelName
        });
        if (onModelSelect) {
            onModelSelect();
        }
    };

    const handleCohereModelSelect = (modelName: string) => {
        setTranscriptModelConfig({ ...transcriptModelConfig, provider: 'cohere', model: modelName });
        onModelSelect?.();
    };

    const engineName = (provider: TranscriptModelProps['provider']) =>
        LOCAL_ENGINES.find((engine) => engine.provider === provider)?.name ?? provider;
    // Looking at the models of another engine changes nothing until one of them is chosen
    const isEngineInUse = uiProvider === transcriptModelConfig.provider;

    return (
        <div className="space-y-6">
            <SettingsGroup>
                <SettingsRow
                    label="Engine"
                    htmlFor="transcription-engine"
                    description={isEngineInUse
                        ? LOCAL_ENGINES.find(({ provider }) => provider === uiProvider)?.about
                        : `${engineName(transcriptModelConfig.provider)} is in use until you choose a model below.`}
                >
                    <Select
                        value={uiProvider}
                        onValueChange={(value) => {
                            const provider = value as TranscriptModelProps['provider'];
                            setUiProvider(provider);
                            if (!isLocal(provider)) {
                                fetchApiKey(provider);
                            }
                        }}
                    >
                        <SelectTrigger id="transcription-engine" className="w-56">
                            <SelectValue placeholder="Select engine">{engineName(uiProvider)}</SelectValue>
                        </SelectTrigger>
                        <SelectContent align="end">
                            {LOCAL_ENGINES.map(({ provider, name, about }) => (
                                <SelectItem key={provider} value={provider}>
                                    <span className="block">{name}</span>
                                    <span className="block text-xs text-ink-muted">{about}</span>
                                </SelectItem>
                            ))}
                        </SelectContent>
                    </Select>
                </SettingsRow>

                {isEngineInUse && isLocal(uiProvider) && (
                    <LanguageSelection
                        selectedLanguage={selectedLanguage}
                        disabled={isRecording}
                        provider={transcriptModelConfig.provider}
                        model={transcriptModelConfig.model}
                    />
                )}

                {!isLocal(uiProvider) && (
                    <SettingsRow label="Model" htmlFor="transcription-model">
                        <Select
                            value={transcriptModelConfig.model}
                            onValueChange={(value) => {
                                const model = value as TranscriptModelProps['model'];
                                setTranscriptModelConfig({ ...transcriptModelConfig, provider: uiProvider, model });
                            }}
                        >
                            <SelectTrigger id="transcription-model" className="w-56">
                                <SelectValue placeholder="Select model" />
                            </SelectTrigger>
                            <SelectContent align="end">
                                {modelOptions[uiProvider].map((model) => (
                                    <SelectItem key={model} value={model}>{model}</SelectItem>
                                ))}
                            </SelectContent>
                        </Select>
                    </SettingsRow>
                )}

                {requiresApiKey && apiKeyError && (
                    <SettingsError message="The API key could not be read" error={apiKeyError} onRetry={() => askForApiKeys().then(() => fetchApiKey(uiProvider))} />
                )}
                {requiresApiKey && !apiKeyError && (
                    <SettingsRow label="API key" htmlFor="transcription-api-key" description={apiKey && apiKeysStatus && keysPlace(apiKeysStatus)}>
                        <ApiKeyInput
                            id="transcription-api-key"
                            value={apiKey || ''}
                            onChange={setApiKey}
                            isLocked={isApiKeyLocked}
                            onLockedChange={setIsApiKeyLocked}
                        />
                    </SettingsRow>
                )}
            </SettingsGroup>

            {uiProvider === 'localWhisper' && (
                <ModelManager
                    selectedModel={transcriptModelConfig.provider === 'localWhisper' ? transcriptModelConfig.model : undefined}
                    onModelSelect={handleWhisperModelSelect}
                    autoSave={true}
                />
            )}

            {uiProvider === 'parakeet' && (
                <ParakeetModelManager
                    selectedModel={transcriptModelConfig.provider === 'parakeet' ? transcriptModelConfig.model : undefined}
                    onModelSelect={handleParakeetModelSelect}
                    autoSave={true}
                />
            )}

            {uiProvider === 'tinyasr' && (
                <TinyAsrModelManager
                    selectedModel={transcriptModelConfig.provider === 'tinyasr' ? transcriptModelConfig.model : undefined}
                    onModelSelect={handleTinyAsrModelSelect}
                    autoSave={true}
                />
            )}

            {uiProvider === 'cohere' && (
                <CohereModelManager
                    selectedModel={transcriptModelConfig.provider === 'cohere' ? transcriptModelConfig.model : undefined}
                    onModelSelect={handleCohereModelSelect}
                    autoSave={true}
                />
            )}
        </div>
    );
}
