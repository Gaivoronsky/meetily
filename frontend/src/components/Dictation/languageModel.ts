import { useContext, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { CLAUDE_CODE_MODELS, claudeModelName } from '@/components/ClaudeCodeStatus';
import { CLAUDE_FALLBACK_MODELS, GEMINI_FALLBACK_MODELS, GROK_FALLBACK_MODELS, GROQ_FALLBACK_MODELS, MODEL_LIST_COMMANDS, OPENAI_FALLBACK_MODELS } from '@/components/ModelSettingsModal';
import { useConfig } from '@/contexts/ConfigContext';
import { DictationContext } from '@/contexts/DictationContext';
import { WAITING_FOR_KEYS } from '@/lib/apiKeys';
import { BuiltInAIAPI, isModelAvailable } from '@/lib/builtin-ai';
import { starredFirst, SUMMARY_MODEL, type DictationMode } from '@/lib/dictation';
import { configService } from '@/services/configService';

const PROVIDERS: Record<string, string> = {
  ollama: 'Ollama', 'builtin-ai': 'Built-in AI', openai: 'OpenAI', claude: 'Claude API', groq: 'Groq', openrouter: 'OpenRouter',
  gemini: 'Gemini', grok: 'Grok', 'custom-openai': 'Custom', 'claude-code': 'Claude',
};
const COMPANIES: Record<string, string> = { claude: 'Anthropic', gemini: 'Google', grok: 'xAI', 'claude-code': 'Anthropic through your Claude account' };
/** Providers with an API key, and what they offer until their own list is there */
const WITH_KEY = {
  claude: CLAUDE_FALLBACK_MODELS, gemini: GEMINI_FALLBACK_MODELS, grok: GROK_FALLBACK_MODELS, groq: GROQ_FALLBACK_MODELS,
  openai: OPENAI_FALLBACK_MODELS, openrouter: [] as string[],
};
type KeyProvider = keyof typeof WITH_KEY;
const KEY_PROVIDERS = Object.keys(WITH_KEY) as KeyProvider[];

/** The provider and its model, or null for Claude Code and for the model of the summaries */
export function ownModel(languageModel: string): { provider: string; model: string } | null {
  const [provider, ...model] = languageModel.split('/');
  return model.length > 0 ? { provider, model: model.join('/') } : null;
}

export const isClaudeCode = (languageModel: string) => languageModel !== SUMMARY_MODEL && ownModel(languageModel) === null;

/** The server at this address, or null if it is this computer */
function serverOf(address: string | null | undefined): string | null {
  if (!address) return null;
  try {
    const { hostname } = new URL(address);
    return /^(localhost|127\.\d+\.\d+\.\d+|\[::1\]|0\.0\.0\.0)$/.test(hostname) ? null : hostname;
  } catch {
    return address;
  }
}

const nameOf = (provider: string, model: string) => (provider === 'claude-code' ? claudeModelName(model) : `${PROVIDERS[provider] ?? provider}: ${model}`);

/** "Claude Haiku", or "Ollama: llama3.2" for another provider and for the model of the summaries */
export function useLanguageModelName(): (languageModel: string) => string {
  const { modelConfig, isModelConfigSaved } = useConfig();
  return (languageModel) => {
    const own = ownModel(languageModel);
    if (own) return nameOf(own.provider, own.model);
    if (languageModel !== SUMMARY_MODEL) return claudeModelName(languageModel);
    return isModelConfigSaved ? nameOf(modelConfig.provider, modelConfig.model) : 'No summary model';
  };
}

/** The company or the server that gets the words from this provider, or null if its models run on this computer */
export function useReceiver(): (provider: string) => string | null {
  const { modelConfig } = useConfig();
  return (provider) => (provider === 'builtin-ai' ? null
    : provider === 'ollama' ? serverOf(modelConfig.ollamaEndpoint)
      // Its address is only known here while it writes the summaries
      : provider === 'custom-openai' ? (modelConfig.customOpenAIEndpoint ? serverOf(modelConfig.customOpenAIEndpoint) : 'your custom server')
        : COMPANIES[provider] ?? PROVIDERS[provider] ?? provider);
}

/** Where the words go, for every model but those of Claude Code */
export function useLanguageModelAbout(): (mode: DictationMode) => string {
  const { modelConfig, isModelConfigSaved, providerApiKeys, apiKeysStatus } = useConfig();
  const name = useLanguageModelName()(SUMMARY_MODEL);
  const receiverOf = useReceiver();
  return ({ context, language_model }) => {
    const own = ownModel(language_model);
    if (!own && !isModelConfigSaved) return 'Choose a model in Settings > Summary first.';
    const provider = own?.provider ?? modelConfig.provider;
    if (own && KEY_PROVIDERS.includes(provider as KeyProvider) && !providerApiKeys[provider as KeyProvider]?.trim()) {
      if (!apiKeysStatus) return WAITING_FOR_KEYS;
      if (apiKeysStatus.error) return 'The API keys could not be read, so the text stays as it was said. Settings > Summary tells why.';
      return `There is no key for ${PROVIDERS[provider]}, so the text stays as it was said. Keys are in Settings > Summary.`;
    }
    const server = receiverOf(provider);
    const what = Object.values(context).some(Boolean) ? 'Your words and the context are' : 'Your words are';
    const where = server ? `${what} sent to ${server}.` : 'Runs on this computer.';
    return own ? where : `${name}. ${where} Change it in Settings > Summary.`;
  };
}

/** What can write texts without any key: a model that is downloaded here, or else Claude Code. For the setup, which only offers it. */
export async function readyLanguageModel(): Promise<string | null> {
  const models = await BuiltInAIAPI.listModels().catch(() => []);
  const downloaded = models.find(({ status }) => isModelAvailable(status));
  if (downloaded) return `builtin-ai/${downloaded.name}`;
  const claude = await invoke<{ installed: boolean; signed_in: boolean }>('get_claude_code_status').catch(() => null);
  return claude?.installed && claude.signed_in ? 'haiku' : null;
}

/** What can write the texts of a mode: the models that are downloaded, and those of the providers with a key. */
export function useLanguageModels(current: string) {
  const { modelOptions, isModelConfigSaved, providerApiKeys } = useConfig();
  const nameOfModel = useLanguageModelName();
  const [lists, setLists] = useState<Record<string, string[]>>({});
  const keyProviders = KEY_PROVIDERS.filter((provider) => providerApiKeys[provider]?.trim());

  /** Only when the list is opened: the companies are asked for their models */
  const load = async () => {
    const list = async (provider: string, models: Promise<string[]>) => {
      try {
        const found = await models;
        if (found.length > 0) setLists((known) => ({ ...known, [provider]: found }));
      } catch (error) {
        console.error(`Failed to list the models of ${provider}:`, error);
      }
    };
    await Promise.all([
      list('builtin-ai', BuiltInAIAPI.listModels().then((models) => models.filter(({ status }) => isModelAvailable(status)).map(({ name }) => name))),
      list('custom-openai', configService.getCustomOpenAIConfig().then((config) => (config?.model ? [config.model] : []))),
      ...keyProviders.filter((provider) => !lists[provider]).map((provider) => list(provider, invoke<Array<{ id: string }>>(
        MODEL_LIST_COMMANDS[provider] ?? 'get_openrouter_models', { apiKey: providerApiKeys[provider] },
      ).then((models) => models.map(({ id }) => id)))),
    ]);
  };

  const own = (provider: string, models: string[]) => models.map((model) => `${provider}/${model}`);
  const values = [
    ...CLAUDE_CODE_MODELS,
    ...(isModelConfigSaved || current === SUMMARY_MODEL ? [SUMMARY_MODEL] : []),
    ...own('builtin-ai', lists['builtin-ai'] ?? []),
    ...own('ollama', modelOptions.ollama),
    ...own('custom-openai', lists['custom-openai'] ?? []),
    ...keyProviders.flatMap((provider) => own(provider, lists[provider] ?? WITH_KEY[provider])),
  ];
  // It may be gone, or not loaded yet
  if (!values.includes(current)) values.push(current);
  const starred = useContext(DictationContext)?.overview?.settings.starred_models;
  const options = starredFirst(values, starred, (value) => value).map((value) => ({ value, label: value === SUMMARY_MODEL ? 'As for summaries' : nameOfModel(value) }));
  return { options, load };
}
