import React, { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Globe, Plus, X } from 'lucide-react';
import { CLAUDE_CODE_MODELS, ClaudeCodeStatus, claudeModelName } from '@/components/ClaudeCodeStatus';
import { ShortcutRow } from '@/components/Settings/ShortcutRow';
import { Button } from '@/components/ui/button';
import { Command, CommandEmpty, CommandGroup, CommandInput, CommandItem, CommandList } from '@/components/ui/command';
import { Input } from '@/components/ui/input';
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { SettingsBlock, SettingsGroup, SettingsRow } from '@/components/ui/settings-group';
import { Switch } from '@/components/ui/switch';
import { Textarea } from '@/components/ui/textarea';
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs';
import { useConfig } from '@/contexts/ConfigContext';
import { useDraft } from '@/hooks/useDraft';
import { pauseAllShortcuts, useShortcutOwner } from '@/hooks/useShortcutOwner';
import { hasTone, PRESETS, siteHost, SUMMARY_MODEL, usesModel, withPreset, type DictationMode, type Polish, type Preset, type Tone } from '@/lib/dictation';
import { languageNames, TinyAsrAPI } from '@/lib/tinyasr';
import { useSummaryModelAbout } from './languageModel';
import { PresetIcon } from './PresetIcon';
import { ProgramIcon } from './ProgramIcon';

interface Program { id: string; name: string }

const WHISPER_LANGUAGES = ['en', 'ru', 'uk', 'de', 'fr', 'es', 'it', 'pt', 'pl', 'tr', 'nl', 'cs', 'sv', 'fi', 'el', 'he', 'ar', 'hi', 'zh', 'ja', 'ko', 'vi', 'id'];

/** Languages that the transcription model can be told */
function useLanguages(): string[] {
  const { transcriptModelConfig: { provider, model } } = useConfig();
  const [languages, setLanguages] = useState<string[]>([]);
  useEffect(() => {
    if (provider === 'tinyasr') {
      TinyAsrAPI.getAvailableModels()
        .then((models) => setLanguages(models.find(({ name }) => name === model)?.languages ?? []))
        .catch((error) => console.error('Failed to load TinyASR languages:', error));
    } else {
      setLanguages(provider === 'localWhisper' ? WHISPER_LANGUAGES : []);
    }
  }, [provider, model]);
  return languages;
}

function Chip({ children, name, onRemove }: { children: React.ReactNode; name: string; onRemove: () => void }) {
  return (
    <li className="flex h-7 items-center gap-1.5 rounded-md border border-line bg-control pl-2 text-ctl">
      {children}<span className="max-w-[180px] truncate">{name}</span>
      <button type="button" onClick={onRemove} aria-label={`Remove ${name}`} className="mr-1 rounded-sm p-0.5 text-ink-muted hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
        <X className="size-3" />
      </button>
    </li>
  );
}

function Places({ mode, others, onChange }: { mode: DictationMode; others: DictationMode[]; onChange: (change: Partial<DictationMode>) => void }) {
  const [programs, setPrograms] = useState<Program[]>([]);
  const [isOpen, setIsOpen] = useState(false);
  const [search, setSearch] = useState('');
  useEffect(() => {
    invoke<Program[]>('list_programs').then(setPrograms).catch((error) => console.error('Failed to list the programs:', error));
  }, []);

  const site = siteHost(search);
  /** Adding it here takes it from there */
  const usedBy = (kind: 'apps' | 'sites', place: string) => {
    const owner = others.find((other) => other[kind].includes(place));
    return owner && <span className="ml-auto truncate pl-2 text-xs text-ink-muted">Used by {owner.name}</span>;
  };
  const close = () => { setIsOpen(false); setSearch(''); };
  return (
    <SettingsBlock className="flex flex-wrap items-center gap-2">
      <ul className="contents">
        {mode.apps.map((id) => (
          <Chip key={id} name={programs.find((program) => program.id === id)?.name ?? id} onRemove={() => onChange({ apps: mode.apps.filter((app) => app !== id) })}>
            <ProgramIcon id={id} />
          </Chip>
        ))}
        {mode.sites.map((host) => (
          <Chip key={host} name={host} onRemove={() => onChange({ sites: mode.sites.filter((other) => other !== host) })}>
            <Globe aria-hidden="true" className="size-3.5 text-ink-muted" />
          </Chip>
        ))}
      </ul>
      <Popover open={isOpen} onOpenChange={(open) => { setIsOpen(open); if (!open) setSearch(''); }} modal>
        <PopoverTrigger asChild><Button variant="outline"><Plus /> Add app or site</Button></PopoverTrigger>
        <PopoverContent align="start" className="w-72 p-0">
          <Command>
            <CommandInput placeholder="App, or address of a site" value={search} onValueChange={setSearch} />
            <CommandList>
              <CommandEmpty>No such app. For a site, type its address.</CommandEmpty>
              <CommandGroup>
                {site && !mode.sites.includes(site) && (
                  <CommandItem value={search} onSelect={() => { onChange({ sites: [...mode.sites, site] }); close(); }}>
                    <Globe /> {site} {usedBy('sites', site)}
                  </CommandItem>
                )}
                {programs.filter(({ id }) => !mode.apps.includes(id)).map(({ id, name }) => (
                  <CommandItem key={id} value={`${name} ${id}`} onSelect={() => { onChange({ apps: [...mode.apps, id] }); close(); }}>
                    {isOpen && <ProgramIcon id={id} />} {name} {usedBy('apps', id)}
                  </CommandItem>
                ))}
              </CommandGroup>
            </CommandList>
          </Command>
        </PopoverContent>
      </Popover>
    </SettingsBlock>
  );
}

const TONES: Array<[Tone, string]> = [['casual', 'Casual'], ['relaxed', 'Relaxed'], ['neutral', 'As spoken'], ['polite', 'Polite'], ['formal', 'Formal']];
const TONE_ABOUT: Record<Tone, string> = {
  casual: 'Small letters and little punctuation, as to a close friend.', relaxed: 'As to a colleague you know well.',
  neutral: 'Your own tone.', polite: 'Polite and professional.', formal: 'Complete sentences, no slang, no short forms.',
};
const POLISH: Array<[Polish, string]> = [['light', 'Light'], ['standard', 'Standard'], ['heavy', 'Heavy']];
const POLISH_ABOUT: Record<Polish, string> = {
  light: 'Your words, with punctuation. The tone stays yours.', standard: 'Your words, with correct grammar.', heavy: 'Clumsy sentences are rewritten.',
};

const CONTEXT = [
  { id: 'application', label: 'Application', description: 'The name of the program and the address of the open page.' },
  { id: 'selected_text', label: 'Selected text', description: 'What is selected when you start to speak.' },
  { id: 'copied_text', label: 'Copied text', description: 'What is on the clipboard.' },
] as const;

interface ModeEditorProps {
  mode: DictationMode;
  others: DictationMode[];
  onChange: (mode: DictationMode) => Promise<boolean>;
  onDelete: () => void;
}

export function ModeEditor({ mode, others, onChange, onDelete }: ModeEditorProps) {
  const languages = useLanguages();
  const change = (part: Partial<DictationMode>) => onChange({ ...mode, ...part });
  const name = useDraft(mode.name, (text) => change({ name: text }), { clean: (text) => text.trim() || mode.name });
  const instructions = useDraft(mode.instructions, (text) => change({ instructions: text }));
  const shortcutOwner = useShortcutOwner(mode.id);
  const hasModel = usesModel(mode);
  const isClaude = hasModel && mode.language_model !== SUMMARY_MODEL;
  const summaryModelAbout = useSummaryModelAbout();
  const { isModelConfigSaved } = useConfig();
  /** Then the words stay, and with them the tone */
  const isLight = mode.preset === 'message' && mode.polish === 'light';
  // The model may have been changed since
  const isUnknownLanguage = mode.language !== null && mode.language !== 'auto' && !languages.includes(mode.language);

  return (
    <div className="space-y-6">
      <SettingsGroup footer={PRESETS.find(({ id }) => id === mode.preset)?.description}>
        <SettingsRow label="Name" htmlFor="mode-name">
          <Input id="mode-name" value={name.text} maxLength={40} onChange={(event) => name.change(event.target.value)} onBlur={name.leave} className="w-56" />
        </SettingsRow>
        <SettingsRow label="Preset" htmlFor="mode-preset">
          <Select value={mode.preset} onValueChange={(preset) => onChange(withPreset(mode, preset as Preset))}>
            <SelectTrigger id="mode-preset" className="w-56"><SelectValue /></SelectTrigger>
            <SelectContent>{PRESETS.map((preset) => <SelectItem key={preset.id} value={preset.id}>{preset.name}</SelectItem>)}</SelectContent>
          </Select>
        </SettingsRow>
        {mode.preset === 'message' && (
          <SettingsRow label="Corrections" description={POLISH_ABOUT[mode.polish]}>
            <Tabs value={mode.polish} onValueChange={(polish) => change({ polish: polish as Polish })}>
              <TabsList aria-label="Corrections">{POLISH.map(([id, name]) => <TabsTrigger key={id} value={id}>{name}</TabsTrigger>)}</TabsList>
            </Tabs>
          </SettingsRow>
        )}
        {hasTone(mode.preset) && (
          <SettingsRow label="Tone" description={TONE_ABOUT[isLight ? 'neutral' : mode.tone]}>
            <Tabs value={isLight ? 'neutral' : mode.tone} onValueChange={(tone) => change({ tone: tone as Tone })}>
              <TabsList aria-label="Tone">{TONES.map(([id, name]) => <TabsTrigger key={id} value={id} disabled={isLight}>{name}</TabsTrigger>)}</TabsList>
            </Tabs>
          </SettingsRow>
        )}
        {mode.preset === 'custom' && (
          <SettingsBlock className="space-y-2">
            <label htmlFor="mode-instructions">Instructions</label>
            <Textarea
              id="mode-instructions" rows={5} value={instructions.text} onChange={(event) => instructions.change(event.target.value)}
              onBlur={instructions.leave}
              placeholder="For example: translate into English and keep it informal."
            />
          </SettingsBlock>
        )}
      </SettingsGroup>

      {mode.preset === 'custom' && (
        <SettingsGroup title="Context" description="What the language model may see besides your words">
          {CONTEXT.map(({ id, label, description }) => (
            <SettingsRow key={id} htmlFor={`mode-${id}`} label={label} description={description}>
              <Switch id={`mode-${id}`} checked={mode.context[id]} onCheckedChange={(checked) => change({ context: { ...mode.context, [id]: checked } })} />
            </SettingsRow>
          ))}
        </SettingsGroup>
      )}

      <SettingsGroup title="Models">
        <SettingsRow label="Language" htmlFor="mode-language" description={languages.length === 0 ? 'This transcription model detects it by itself.' : undefined}>
          <Select value={mode.language ?? 'default'} disabled={languages.length === 0 && mode.language === null} onValueChange={(language) => change({ language: language === 'default' ? null : language })}>
            <SelectTrigger id="mode-language" className="w-56"><SelectValue /></SelectTrigger>
            <SelectContent>
              <SelectItem value="default">As in the settings</SelectItem>
              <SelectItem value="auto">Auto-detect</SelectItem>
              {isUnknownLanguage && <SelectItem value={mode.language!}>{languageNames.of(mode.language!) ?? mode.language} (not in this model)</SelectItem>}
              {languages.map((code) => <SelectItem key={code} value={code}>{languageNames.of(code) ?? code}</SelectItem>)}
            </SelectContent>
          </Select>
        </SettingsRow>
        {hasModel && (
          <SettingsRow label="Language model" htmlFor="mode-model" description={isClaude ? 'Haiku answers fastest.' : summaryModelAbout(mode)}>
            <Select value={mode.language_model} onValueChange={(language_model) => change({ language_model })}>
              <SelectTrigger id="mode-model" className="w-56"><SelectValue /></SelectTrigger>
              <SelectContent>
                {CLAUDE_CODE_MODELS.map((model) => <SelectItem key={model} value={model}>{claudeModelName(model)}</SelectItem>)}
                {(isModelConfigSaved || !isClaude) && <SelectItem value={SUMMARY_MODEL}>As for summaries</SelectItem>}
              </SelectContent>
            </Select>
          </SettingsRow>
        )}
        {isClaude && <SettingsBlock><ClaudeCodeStatus /></SettingsBlock>}
      </SettingsGroup>

      <SettingsGroup title="Activate for apps" description="This mode is used when you dictate there">
        <Places mode={mode} others={others} onChange={change} />
      </SettingsGroup>

      <SettingsGroup title="More">
        <ShortcutRow
          id="mode-shortcut" label="Shortcut" description="Starts a dictation in this mode." value={mode.shortcut} defaultValue={null}
          onChange={(shortcut) => change({ shortcut })} ownerOf={shortcutOwner} onListening={pauseAllShortcuts}
        />
        <SettingsRow label="Other sound" htmlFor="mode-sound" description="While you speak">
          <Select value={mode.other_sound ?? 'default'} onValueChange={(sound) => change({ other_sound: sound === 'default' ? null : sound as DictationMode['other_sound'] })}>
            <SelectTrigger id="mode-sound" className="w-56"><SelectValue /></SelectTrigger>
            <SelectContent>
              <SelectItem value="default">As in the settings</SelectItem>
              <SelectItem value="pause">Pause</SelectItem>
              <SelectItem value="muffle">Muffle</SelectItem>
              <SelectItem value="mute">Mute</SelectItem>
              <SelectItem value="lower">Lower</SelectItem>
              <SelectItem value="keep">Keep playing</SelectItem>
            </SelectContent>
          </Select>
        </SettingsRow>
        <SettingsRow label="Insert the text" htmlFor="mode-paste" description="Otherwise it is only copied">
          <Select value={mode.auto_paste === null ? 'default' : String(mode.auto_paste)} onValueChange={(paste) => change({ auto_paste: paste === 'default' ? null : paste === 'true' })}>
            <SelectTrigger id="mode-paste" className="w-56"><SelectValue /></SelectTrigger>
            <SelectContent>
              <SelectItem value="default">As in the settings</SelectItem>
              <SelectItem value="true">On</SelectItem>
              <SelectItem value="false">Off</SelectItem>
            </SelectContent>
          </Select>
        </SettingsRow>
        <SettingsRow label="Fit the first letter" htmlFor="mode-capital" description="Small when you continue a sentence.">
          <Switch id="mode-capital" checked={mode.fit_capital} onCheckedChange={(fit_capital) => change({ fit_capital })} />
        </SettingsRow>
      </SettingsGroup>

      {others.length > 0 && <Button variant="ghost" className="text-danger-ink" onClick={onDelete}>Delete this mode</Button>}
    </div>
  );
}
