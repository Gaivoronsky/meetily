import { claudeModelName } from '@/components/ClaudeCodeStatus';
import { useConfig } from '@/contexts/ConfigContext';
import { SUMMARY_MODEL, type DictationMode } from '@/lib/dictation';

const PROVIDERS: Record<string, string> = {
  ollama: 'Ollama', 'builtin-ai': 'Built-in AI', openai: 'OpenAI', claude: 'Claude API', groq: 'Groq', openrouter: 'OpenRouter',
  'custom-openai': 'Custom', 'claude-code': 'Claude',
};
const COMPANIES: Record<string, string> = { claude: 'Anthropic', 'claude-code': 'Anthropic through your Claude account' };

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

/** "Claude Haiku", or "Ollama: llama3.2" for the model of the summaries */
export function useLanguageModelName(): (model: string) => string {
  const { modelConfig, isModelConfigSaved } = useConfig();
  return (model) => {
    if (model !== SUMMARY_MODEL) return claudeModelName(model);
    if (!isModelConfigSaved) return 'No summary model';
    if (modelConfig.provider === 'claude-code') return claudeModelName(modelConfig.model);
    return `${PROVIDERS[modelConfig.provider] ?? modelConfig.provider}: ${modelConfig.model}`;
  };
}

/** Which model writes the summaries, and where the words go with it */
export function useSummaryModelAbout(): (mode: DictationMode) => string {
  const { modelConfig, isModelConfigSaved } = useConfig();
  const name = useLanguageModelName()(SUMMARY_MODEL);
  return ({ context }) => {
    if (!isModelConfigSaved) return 'Choose a model in Settings > Summary first.';
    const { provider } = modelConfig;
    const server = provider === 'builtin-ai' ? null
      : provider === 'ollama' ? serverOf(modelConfig.ollamaEndpoint)
        : provider === 'custom-openai' ? serverOf(modelConfig.customOpenAIEndpoint)
          : COMPANIES[provider] ?? PROVIDERS[provider] ?? provider;
    const what = Object.values(context).some(Boolean) ? 'Your words and the context are' : 'Your words are';
    return `${name}. ${server ? `${what} sent to ${server}.` : 'Runs on this computer.'} Change it in Settings > Summary.`;
  };
}
