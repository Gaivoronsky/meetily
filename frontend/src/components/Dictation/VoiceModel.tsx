import React, { useCallback, useContext, useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Select, SelectContent, SelectGroup, SelectItem, SelectLabel, SelectTrigger, SelectValue } from '@/components/ui/select';
import { SettingsError, SettingsRow } from '@/components/ui/settings-group';
import { useConfig } from '@/contexts/ConfigContext';
import { DictationContext } from '@/contexts/DictationContext';
import { useTranscriptionModels } from '@/hooks/useTranscriptionModels';
import { keysPlace, keysProblem, type ApiKeysStatus } from '@/lib/apiKeys';
import { COHERE_LANGUAGES_NOTE } from '@/lib/cohere';
import { localModelName, starredFirst, voiceCompany } from '@/lib/dictation';
import { isEnglishOnly } from '@/lib/parakeet';

/** In a list the languages matter: somebody who speaks another one would get nonsense */
const nameOfOwn = (id: string) => {
  const note = id.startsWith('cohere/') ? COHERE_LANGUAGES_NOTE : isEnglishOnly(id.slice(id.indexOf('/') + 1)) && 'English only';
  return `${localModelName({ voice_model: id })}${note ? ` (${note})` : ''}`;
};

export interface VoiceModels {
  models: Array<{ id: string; company: string; name: string }>;
  /** The companies whose key is stored, as the first part of the ID */
  with_key: string[];
  keys: ApiKeysStatus;
}

interface VoiceModelRowsProps {
  value: string | null;
  onChange: (model: string | null) => void;
}

/** Which model writes down the sound: the one of the settings, another one on this Mac, or one of a company with the user's own key. */
export function VoiceModelRows({ value, onChange }: VoiceModelRowsProps) {
  const [known, setKnown] = useState<VoiceModels | null>(null);
  const { availableModels, fetchModels } = useTranscriptionModels(undefined);
  // The other settings show the same keys: all of them are in one item
  const { askForApiKeys, refreshApiKeys } = useConfig();
  const [isLocalKnown, setIsLocalKnown] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [key, setKey] = useState('');
  const [isChanging, setIsChanging] = useState(false);
  const field = useRef<HTMLInputElement>(null);
  const change = useRef<HTMLButtonElement>(null);
  /** What gets the focus when the rows have changed. Only after the user has done something here. */
  const focusNext = useRef<'field' | 'change' | null>(null);
  const load = useCallback(async () => {
    try {
      setKnown(await invoke<VoiceModels>('get_voice_models'));
      setError(null);
    } catch (reason) {
      setError(String(reason));
    }
  }, []);
  useEffect(() => { void load(); }, [load]);
  useEffect(() => { void fetchModels().then(() => setIsLocalKnown(true)); }, [fetchModels]);
  useEffect(() => {
    const next = focusNext.current === 'field' ? field.current : focusNext.current === 'change' ? change.current : null;
    if (!next) return;
    next.focus();
    focusNext.current = null;
  });

  // Also while the models are not known: the sound goes there anyway
  const company = voiceCompany({ voice_model: value });
  const ownName = localModelName({ voice_model: value });
  const own = availableModels.map(({ provider, name }) => `${provider === 'whisper' ? 'localWhisper' : provider}/${name}`);
  const starredIds = useContext(DictationContext)?.overview?.settings.starred_models ?? [];
  const all = [...own.map((id) => ({ id, name: nameOfOwn(id) })), ...(known?.models ?? []).map(({ id, company, name }) => ({ id, name: `${company} ${name}` }))];
  const starred = starredFirst(all.filter(({ id }) => starredIds.includes(id)), starredIds, ({ id }) => id);
  const others = (ids: string[]) => ids.filter((id) => !starredIds.includes(id));
  const isGone = ownName !== null && isLocalKnown && !own.includes(value!);
  const provider = value?.split('/')[0] ?? '';
  const hasKey = known === null || known.with_key.includes(provider);
  const store = async (next: string) => {
    try {
      await invoke('set_voice_model_key', { provider, key: next });
      setKey('');
      setIsChanging(false);
      focusNext.current = next ? 'change' : 'field';
    } catch (reason) {
      toast.error('Could not save the key', { description: String(reason) });
    }
    void refreshApiKeys();
    await load();
  };
  const stop = () => {
    setKey('');
    setIsChanging(false);
    focusNext.current = 'change';
  };

  return (
    <>
      <SettingsRow
        label="Voice model" htmlFor="mode-voice"
        description={company ? `The sound is sent to ${company}. If it does not answer, this Mac writes the text.`
          : isGone ? 'It is not downloaded, so the model of Settings > Transcription writes the text.'
            : `${ownName ? 'Only for this mode.' : 'The one of Settings > Transcription.'} The sound stays on this Mac.`}
      >
        <Select value={value ?? 'local'} onValueChange={(id) => { setIsChanging(false); setKey(''); focusNext.current = 'field'; onChange(id === 'local' ? null : id); }}>
          <SelectTrigger id="mode-voice" className="w-56"><SelectValue /></SelectTrigger>
          <SelectContent>
            <SelectItem value="local">As in the settings</SelectItem>
            {starred.length > 0 && (
              <SelectGroup>
                <SelectLabel>With a star</SelectLabel>
                {starred.map(({ id, name }) => <SelectItem key={id} value={id}>{name}</SelectItem>)}
              </SelectGroup>
            )}
            {(others(own).length > 0 || ownName) && (
              <SelectGroup>
                <SelectLabel>On this Mac</SelectLabel>
                {ownName && !own.includes(value!) && <SelectItem value={value!}>{ownName}</SelectItem>}
                {others(own).map((id) => <SelectItem key={id} value={id}>{nameOfOwn(id)}</SelectItem>)}
              </SelectGroup>
            )}
            <SelectGroup>
              <SelectLabel>With your own key</SelectLabel>
              {company && !known?.models.some(({ id }) => id === value) && <SelectItem value={value!}>{company} {value!.split('/')[1]}</SelectItem>}
              {known?.models.filter(({ id }) => others([id]).length > 0).map((model) => <SelectItem key={model.id} value={model.id}>{model.company} {model.name}</SelectItem>)}
            </SelectGroup>
          </SelectContent>
        </Select>
      </SettingsRow>
      {error !== null && <SettingsError message="The voice models could not be loaded" error={error} onRetry={load} />}
      {company && known?.keys.error && <SettingsError message={keysProblem(known.keys)} error={known.keys.error} onRetry={() => askForApiKeys().then(load)} />}
      {/* Without an answer of the keychain, a field for a new key would look as if there was none */}
      {company && known && (hasKey || !known.keys.error) && (!hasKey || isChanging ? (
        <form
          onSubmit={(event) => { event.preventDefault(); if (key.trim()) void store(key); }}
          // The dialog or the page would take it too
          onKeyDown={(event) => { if (event.key === 'Escape' && isChanging) { event.stopPropagation(); stop(); } }}
        >
          <SettingsRow label={`Key for ${company}`} htmlFor="voice-key" description="From your account there. It pays for the use.">
            <Input ref={field} id="voice-key" type="password" autoComplete="off" value={key} onChange={(event) => setKey(event.target.value)} className="w-44" />
            {isChanging && <Button type="button" variant="ghost" onClick={stop}>Cancel</Button>}
            <Button type="submit" variant="outline" disabled={!key.trim()}>Save</Button>
          </SettingsRow>
        </form>
      ) : (
        <SettingsRow label={`Key for ${company}`} description={`${keysPlace(known.keys)}.`}>
          <Button variant="ghost" onClick={() => store('')}>Remove</Button>
          <Button ref={change} variant="outline" onClick={() => { setIsChanging(true); focusNext.current = 'field'; }}>Change</Button>
        </SettingsRow>
      ))}
    </>
  );
}
