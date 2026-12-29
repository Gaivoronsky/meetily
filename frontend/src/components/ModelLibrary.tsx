import React, { useContext, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Search } from 'lucide-react';
import { toast } from 'sonner';
import { BuiltInModelManager } from '@/components/BuiltInModelManager';
import { CohereModelManager } from '@/components/CohereModelManager';
import { ownModel, useLanguageModels, useReceiver } from '@/components/Dictation/languageModel';
import type { VoiceModels } from '@/components/Dictation/VoiceModel';
import { ModelStar } from '@/components/ModelList';
import { ParakeetModelManager } from '@/components/ParakeetModelManager';
import { matchOption } from '@/components/SearchSelect';
import { KeepModelRow } from '@/components/Settings/KeepModelRow';
import { TinyAsrModelManager } from '@/components/TinyAsrModelManager';
import type { TranscriptModelProps } from '@/components/TranscriptSettings';
import { ModelManager } from '@/components/WhisperModelManager';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { SettingsGroup, SettingsRow } from '@/components/ui/settings-group';
import { Switch } from '@/components/ui/switch';
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs';
import { useConfig } from '@/contexts/ConfigContext';
import { DictationContext } from '@/contexts/DictationContext';
import { useSettings } from '@/contexts/SettingsContext';
import { SUMMARY_MODEL } from '@/lib/dictation';
import { chooseSummaryModel } from '@/lib/summaryModel';
import { errorText } from '@/lib/utils';

type Place = 'all' | 'here' | 'companies';

/** A model that there is nothing to download for */
interface Listed {
  id: string;
  name: string;
  about: string;
  /** It runs on this computer */
  isHere: boolean;
}

function ListedModels({ title, description, models, query }: { title: string; description: string; models: Listed[]; query: string }) {
  const found = models.filter(({ name, about }) => matchOption(name, query, [about]) > 0);
  return found.length > 0 && (
    <SettingsGroup title={title} description={description}>
      {found.map(({ id, name, about }) => (
        <SettingsRow key={id} label={name} description={about}><ModelStar id={id} name={name} /></SettingsRow>
      ))}
    </SettingsGroup>
  );
}

/** What a mode of dictation can have besides the models that are downloaded here */
function ModelsOfModes({ query, place }: { query: string; place: Place }) {
  const [voice, setVoice] = useState<VoiceModels | null>(null);
  useEffect(() => {
    invoke<VoiceModels>('get_voice_models').then(setVoice).catch((error) => console.error('Failed to load the voice models of companies:', error));
  }, []);
  const receiverOf = useReceiver();
  // Without a question to the companies: they are asked only in a mode
  const { options } = useLanguageModels(SUMMARY_MODEL);
  const isShown = ({ isHere }: Listed) => place === 'all' || isHere === (place === 'here');
  const aboutKey = (company: string, provider: string) => {
    if (voice?.with_key.includes(provider)) return `The sound is sent to ${company}. Your key is there.`;
    return voice?.keys.error ? 'The API keys could not be read. Settings > Summary tells why.' : 'Needs your own key. A mode with this model asks for it.';
  };
  const voiceModels = (voice?.models ?? []).map(({ id, company, name }) => ({
    id, name: `${company} ${name}`, isHere: false, about: aboutKey(company, id.split('/')[0]),
  }));
  const languageModels = options.filter(({ value }) => value !== SUMMARY_MODEL && !value.startsWith('builtin-ai/')).map(({ value, label }) => {
    const receiver = receiverOf(ownModel(value)?.provider ?? 'claude-code');
    return { id: value, name: label, isHere: receiver === null, about: receiver ? `Your words are sent to ${receiver}.` : 'Runs on this computer.' };
  });
  return (
    <>
      <ListedModels title="Voice models with your own key" description="For modes of dictation." models={voiceModels.filter(isShown)} query={query} />
      <ListedModels title="Other language models" description="For modes of dictation. A mode can have more of the same companies." models={languageModels.filter(isShown)} query={query} />
    </>
  );
}

/** All models on one page. The lists are those of the other settings, and a choice here is the same as there. */
export function ModelLibrary() {
  const { transcriptModelConfig, setTranscriptModelConfig, modelConfig, isModelConfigSaved, isModelsInSidebar, setIsModelsInSidebar } = useConfig();
  const { openSettings } = useSettings();
  const hasModes = Boolean(useContext(DictationContext)?.overview?.supported);
  const [text, setText] = useState('');
  const [place, setPlace] = useState<Place>('all');
  const query = text.trim();

  /** The list saves the choice itself */
  const engine = (provider: TranscriptModelProps['provider']) => ({
    selectedModel: transcriptModelConfig.provider === provider ? transcriptModelConfig.model : undefined,
    onModelSelect: (model: string) => setTranscriptModelConfig((config) => ({ ...config, provider, model })),
    autoSave: true,
    query,
    // It can be for a mode only. The meetings keep their model, if they have one
    choosesDownloads: !transcriptModelConfig.model,
  });
  const summarize = (model: string) => chooseSummaryModel(modelConfig, 'builtin-ai', model)
    .catch((error) => toast.error('Could not change the summary model', { description: errorText(error) }));

  return (
    <div className="space-y-6">
      <div className="flex items-center gap-3">
        <div className="relative min-w-0 flex-1">
          <Search aria-hidden="true" className="absolute left-2 top-1/2 size-3.5 -translate-y-1/2 text-ink-muted" />
          <Input type="search" className="pl-7" value={text} onChange={(event) => setText(event.target.value)} placeholder="Find a model or a language" aria-label="Find a model or a language" />
        </div>
        {hasModes && (
          <Tabs value={place} onValueChange={(next) => setPlace(next as Place)}>
            <TabsList aria-label="Where the models run">
              <TabsTrigger value="all">All</TabsTrigger>
              <TabsTrigger value="here">On this Mac</TabsTrigger>
              <TabsTrigger value="companies">Companies</TabsTrigger>
            </TabsList>
          </Tabs>
        )}
      </div>

      {/* A list without a match is not there */}
      <div className="peer space-y-6">
        {place !== 'companies' && (
          <>
            <ParakeetModelManager {...engine('parakeet')} />
            <ModelManager {...engine('localWhisper')} />
            <TinyAsrModelManager {...engine('tinyasr')} />
            <CohereModelManager {...engine('cohere')} />
            <BuiltInModelManager
              selectedModel={isModelConfigSaved && modelConfig.provider === 'builtin-ai' ? modelConfig.model : ''} onModelSelect={summarize} isImmediate query={query}
            />
          </>
        )}
        {hasModes && <ModelsOfModes query={query} place={place} />}
      </div>
      <p role="status" className="!mt-0 hidden text-ink-muted peer-empty:block">No model found</p>

      <SettingsGroup footer={hasModes ? 'The models with a star come first where a mode of dictation chooses its models.' : undefined}>
        <SettingsRow label="Models for summaries" description="Ollama, Claude, and companies with their keys are in the settings of summaries.">
          <Button variant="outline" onClick={() => openSettings('summary')}>Open</Button>
        </SettingsRow>
        {hasModes && <KeepModelRow />}
        <SettingsRow htmlFor="models-in-sidebar" label="Show the models in the sidebar">
          <Switch id="models-in-sidebar" checked={isModelsInSidebar} onCheckedChange={setIsModelsInSidebar} />
        </SettingsRow>
      </SettingsGroup>
    </div>
  );
}
