import React, { useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Globe, LayoutGrid, Plus, SlidersHorizontal, X } from 'lucide-react';
import { ClaudeCodeStatus } from '@/components/ClaudeCodeStatus';
import { SearchSelect } from '@/components/SearchSelect';
import { ShortcutRow } from '@/components/Settings/ShortcutRow';
import { Button } from '@/components/ui/button';
import { Command, CommandEmpty, CommandGroup, CommandInput, CommandItem, CommandList } from '@/components/ui/command';
import { Input } from '@/components/ui/input';
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { SettingsBlock, SettingsGroup, SettingsRow } from '@/components/ui/settings-group';
import { StepSlider } from '@/components/ui/step-slider';
import { Switch } from '@/components/ui/switch';
import { Textarea } from '@/components/ui/textarea';
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs';
import { useConfig } from '@/contexts/ConfigContext';
import { useDraft } from '@/hooks/useDraft';
import { pauseAllShortcuts, useShortcutOwner } from '@/hooks/useShortcutOwner';
import { COHERE_LANGUAGES } from '@/lib/cohere';
import { CATEGORIES, chargesForWords, hasTone, isTuned, liveCompany, localModel, placesOf, POLISH, PRESETS, siteHost, TONES, usesModel, voiceCompany, withoutPlaces, withPreset, type DictationMode, type Polish, type Preset, type Tone } from '@/lib/dictation';
import { LANGUAGES, withSpellings, type Language } from '@/lib/languages';
import { isEnglishOnly } from '@/lib/parakeet';
import { languageNames, TinyAsrAPI } from '@/lib/tinyasr';
import { cn } from '@/lib/utils';
import { isClaudeCode, useLanguageModelAbout, useLanguageModels } from './languageModel';
import { IconPicker } from './IconPicker';
import { PlaceTuning, type LanguageChoice } from './PlaceTuning';
import { VoiceModelRows } from './VoiceModel';
import { ProgramIcon } from './ProgramIcon';

interface Program { id: string; name: string }
/** As they were listed last, so that the next mode has the names of its apps at once */
let knownPrograms: Program[] = [];

/** Not every stored value is a language, and `Intl` throws then */
function languageName(code: string): string {
  if (code === 'auto-translate') return 'Translate to English';
  try {
    return languageNames.of(code) ?? code;
  } catch {
    return code;
  }
}

const WHISPER_LANGUAGES = withSpellings(LANGUAGES.filter(({ code }) => !code.startsWith('auto')));

/** Languages that the voice model can be told */
function useLanguages(mode: DictationMode): Language[] {
  const { transcriptModelConfig } = useConfig();
  const { provider, model } = localModel(mode) ?? transcriptModelConfig;
  const company = voiceCompany(mode);
  const [languages, setLanguages] = useState<Language[]>([]);
  useEffect(() => {
    if (company) {
      setLanguages(WHISPER_LANGUAGES);
    } else if (provider === 'tinyasr') {
      TinyAsrAPI.getAvailableModels()
        .then((models) => {
          const codes = models.find(({ name }) => name === model)?.languages ?? [];
          setLanguages(withSpellings(codes.map((code) => ({ code, name: languageName(code) }))));
        })
        .catch((error) => console.error('Failed to load TinyASR languages:', error));
    } else if (provider === 'cohere') {
      setLanguages(withSpellings(COHERE_LANGUAGES.map((code) => ({ code, name: languageName(code) }))));
    } else {
      setLanguages(provider === 'localWhisper' ? WHISPER_LANGUAGES : []);
    }
  }, [provider, model, company]);
  return languages;
}

/** Only Whisper can, and its fast models have not learned it */
function canTranslate(mode: DictationMode, inSettings: { provider: string; model: string }): boolean {
  const { provider, model } = localModel(mode) ?? inSettings;
  return !voiceCompany(mode) && provider === 'localWhisper' && !/turbo|\.en/.test(model);
}

/**
 * The company wants a tenth more for a stream than for a file: deepgram.com/pricing and elevenlabs.io/pricing/api, December 2026.
 * Without a language, Nova-3 needs its dearer model for several languages in a stream, but not for a file.
 */
function liveTextAbout(mode: DictationMode, languageInSettings: string): string {
  const company = liveCompany(mode);
  const languages = [mode.language ?? languageInSettings, ...Object.values(mode.tunings).map((tuning) => tuning.language ?? '')];
  const isDearer = mode.voice_model === 'deepgram/nova-3' && languages.some((language) => /^auto/.test(language));
  return `Your words in the large recording window while you speak. ${company
    ? `${company} then gets the sound meanwhile, also if you discard the dictation, and charges about 10% more${isDearer ? ', or up to 35% as long as no language is chosen' : ''}. The text comes sooner after the stop.`
    : 'This costs battery.'}`;
}

/** What the choice of a language does not do by itself */
function languageAbout(mode: DictationMode, { provider, model }: { provider: string; model: string }, canChoose: boolean): string | undefined {
  if (!canChoose) return isEnglishOnly(model) ? 'This voice model knows only English.' : 'This transcription model detects it by itself.';
  const hasModel = usesModel(mode);
  if (mode.language === 'en-GB' && !hasModel) return 'British spelling needs a preset with a language model.';
  const company = voiceCompany(mode);
  const isCohere = !company && provider === 'cohere';
  if (mode.language === 'zh-Hant' && !hasModel && (company || isCohere)) return `${company ?? 'Cohere'} may still write Simplified characters. A preset with a language model asks for Traditional ones.`;
  if (isCohere) return 'This voice model knows only 14 languages, not Russian.';
  return company && mode.language && mode.language !== 'auto' ? `If ${company} does not know this language, this Mac writes the text.` : undefined;
}

interface ChipProps { children: React.ReactNode; name: string; isTuned: boolean; isOpen: boolean; onToggle: () => void; onRemove: () => void }

/** A place of a mode. A click shows what is different there. */
function Chip({ children, name, isTuned, isOpen, onToggle, onRemove }: ChipProps) {
  return (
    <li className={cn('flex h-7 items-center rounded-md border border-line text-ctl', isOpen ? 'bg-raised' : 'bg-control')}>
      <button
        type="button" aria-expanded={isOpen} title={`Tune the mode for ${name}`} onClick={onToggle}
        className="flex h-full items-center gap-1.5 rounded-md pl-2 pr-1.5 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
      >
        {children}<span className="max-w-[180px] truncate">{name}</span>
        {isTuned && <><SlidersHorizontal aria-hidden="true" className="size-3" /><span className="sr-only">tuned</span></>}
      </button>
      <button type="button" onClick={onRemove} aria-label={`Remove ${name}`} className="mr-1 rounded-sm p-0.5 text-ink-muted hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
        <X className="size-3" />
      </button>
    </li>
  );
}

interface PlacesProps { mode: DictationMode; others: DictationMode[]; language: LanguageChoice; onChange: (mode: DictationMode) => Promise<boolean> }

function Places({ mode, others, language, onChange }: PlacesProps) {
  const [programs, setPrograms] = useState(knownPrograms);
  const [isOpen, setIsOpen] = useState(false);
  const [search, setSearch] = useState('');
  useEffect(() => {
    invoke<Program[]>('list_programs')
      .then((programs) => { knownPrograms = programs; setPrograms(programs); })
      .catch((error) => console.error('Failed to list the programs:', error));
  }, []);

  /** The one whose tuning is shown */
  const [open, setOpen] = useState<string | null>(null);
  const latest = useRef(mode);
  latest.current = mode;
  /** Words that are saved when their place is taken out must not bring it back */
  const tune = (place: string, next: DictationMode) => (placesOf(latest.current).includes(place) ? onChange(next) : Promise.resolve(true));
  const nameOf = (place: string) => [...programs, ...CATEGORIES].find(({ id }) => id === place)?.name ?? place;
  const chip = (place: string) => ({
    name: nameOf(place), isTuned: isTuned(mode, place), isOpen: open === place,
    onToggle: () => setOpen(open === place ? null : place),
    onRemove: () => { void onChange(withoutPlaces(mode, [place])); },
  });
  const site = siteHost(search);
  /** Adding it here takes it from there */
  const usedBy = (kind: 'apps' | 'sites' | 'categories', place: string) => {
    const owner = others.find((other) => (other[kind] as string[]).includes(place));
    return owner && <span className="ml-auto truncate pl-2 text-xs text-ink-muted">Used by {owner.name}</span>;
  };
  const close = () => { setIsOpen(false); setSearch(''); };
  return (
    <>
      <SettingsBlock className="flex flex-wrap items-center gap-2">
        <ul className="contents">
          {mode.apps.map((id) => (
            <Chip key={id} {...chip(id)}><ProgramIcon id={id} /></Chip>
          ))}
          {mode.sites.map((host) => (
            <Chip key={host} {...chip(host)}><Globe aria-hidden="true" className="size-3.5 text-ink-muted" /></Chip>
          ))}
          {CATEGORIES.filter(({ id }) => mode.categories.includes(id)).map(({ id }) => (
            <Chip key={id} {...chip(id)}><LayoutGrid aria-hidden="true" className="size-3.5 text-ink-muted" /></Chip>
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
                    <CommandItem value={search} onSelect={() => { void onChange({ ...mode, sites: [...mode.sites, site] }); close(); }}>
                      <Globe /> {site} {usedBy('sites', site)}
                    </CommandItem>
                  )}
                  {CATEGORIES.filter(({ id }) => !mode.categories.includes(id)).map(({ id, name }) => (
                    <CommandItem key={id} value={name} onSelect={() => { void onChange({ ...mode, categories: [...mode.categories, id] }); close(); }}>
                      <LayoutGrid /> {name} {usedBy('categories', id)}
                    </CommandItem>
                  ))}
                  {programs.filter(({ id }) => !mode.apps.includes(id)).map(({ id, name }) => (
                    <CommandItem key={id} value={`${name} ${id}`} onSelect={() => { void onChange({ ...mode, apps: [...mode.apps, id] }); close(); }}>
                      {isOpen && <ProgramIcon id={id} />} {name} {usedBy('apps', id)}
                    </CommandItem>
                  ))}
                </CommandGroup>
              </CommandList>
            </Command>
          </PopoverContent>
        </Popover>
      </SettingsBlock>
      {/* Another place has its own unsaved words */}
      {open && placesOf(mode).includes(open) && <PlaceTuning key={open} mode={mode} place={open} name={nameOf(open)} language={language} onChange={(next) => tune(open, next)} />}
    </>
  );
}

const TONE_ABOUT: Record<Tone, string> = {
  casual: 'Small letters and little punctuation, as to a close friend.', relaxed: 'As to a colleague you know well.',
  neutral: 'Your own tone.', polite: 'Polite and professional.', formal: 'Complete sentences, no slang, no short forms.',
};
/** The same message in every tone */
const TONE_EXAMPLE: Record<Tone, string> = {
  casual: 'hey anna, can we do friday instead', relaxed: 'Hey Anna, can we do Friday instead?', neutral: 'Hi Anna, can we move it to Friday?',
  polite: 'Hello Anna, could we move the meeting to Friday, please?', formal: 'Dear Anna, would it be possible to move the meeting to Friday?',
};
const POLISH_ABOUT: Record<Polish, string> = {
  light: 'Your words and your tone, with punctuation. What you correct yourself stays too.',
  standard: 'Your words, with correct grammar. Where you correct yourself, only the correction stays.', heavy: 'Clumsy sentences are rewritten.',
};

const CONTEXT = [
  { id: 'application', label: 'Application', description: 'The program and its kind, the title of its window, the address of the open page, the text before the cursor, your name, the name of this Mac and the time.' },
  { id: 'window', label: 'Text around the cursor', description: 'Also the text after the cursor, other fields such as the recipient of a mail, and names, headings and short texts near it in the window. Password fields are never read.' },
  { id: 'selected_text', label: 'Selected text', description: 'What is selected when you start to speak.' },
  { id: 'copied_text', label: 'Copied text', description: 'What you copy while you speak, or in the 3 seconds before.' },
] as const;
/** Super always sees the others. The text around the cursor is more than most people expect, so it is off at first. */
const isChoice = (id: typeof CONTEXT[number]['id'], { preset, context }: DictationMode) => (
  id === 'window' ? context.application : preset === 'custom'
);

interface ModeEditorProps {
  mode: DictationMode;
  /** Made just now */
  isNew?: boolean;
  others: DictationMode[];
  onChange: (mode: DictationMode) => Promise<boolean>;
  onDelete: () => void;
}

export function ModeEditor({ mode, isNew = false, others, onChange, onDelete }: ModeEditorProps) {
  const languages = useLanguages(mode);
  const change = (part: Partial<DictationMode>) => onChange({ ...mode, ...part });
  const name = useDraft(mode.name, (text) => change({ name: text }), { clean: (text) => text.trim() || mode.name });
  const instructions = useDraft(mode.instructions, (text) => change({ instructions: text }));
  const closingName = useDraft(mode.closing_name, (text) => change({ closing_name: text }), { clean: (text) => text.trim() });
  const shortcutOwner = useShortcutOwner(mode.id);
  const hasModel = usesModel(mode);
  const isClaude = hasModel && isClaudeCode(mode.language_model);
  const languageModelAbout = useLanguageModelAbout();
  const languageModels = useLanguageModels(mode.language_model);
  const { transcriptModelConfig, selectedLanguage } = useConfig();
  const translates = canTranslate(mode, transcriptModelConfig);
  const changeVoice = (voice_model: string | null) => {
    const next = { ...mode, voice_model };
    if (canTranslate(next, transcriptModelConfig)) return onChange(next);
    const withLanguage = <T extends { language: string | null }>(each: T): T => (each.language === 'auto-translate' ? { ...each, language: null } : each);
    return onChange({ ...withLanguage(next), tunings: Object.fromEntries(Object.entries(mode.tunings).map(([place, tuning]) => [place, withLanguage(tuning)])) });
  };
  /** A mode that becomes Super asks for the text around the cursor once, where its switch stands afterwards */
  const [question, setQuestion] = useState<'open' | 'answered' | null>(isNew && mode.preset === 'super' ? 'open' : null);
  const changePreset = (preset: Preset) => {
    setQuestion(preset === 'super' && !mode.context.window ? 'open' : null);
    return onChange(withPreset(mode, preset));
  };
  /** Then the words stay, and with them the tone */
  const isLight = mode.preset === 'message' && mode.polish === 'light';
  const tone = isLight ? 'neutral' : mode.tone;
  const language: LanguageChoice = {
    options: (chosen) => {
      // The model may have been changed since
      const isUnknown = chosen !== null && chosen !== 'auto' && !languages.some(({ code }) => code === chosen) && !(translates && chosen === 'auto-translate');
      return [
        { value: 'auto', label: 'Auto-detect' },
        ...(translates ? [{ value: 'auto-translate', label: 'Translate to English' }] : []),
        ...(isUnknown ? [{ value: chosen, label: `${languageName(chosen)} (not in this model)` }] : []),
        ...languages.map(({ code, name }) => ({ value: code, label: name, hint: code })),
      ];
    },
    about: (chosen) => languageAbout({ ...mode, language: chosen }, localModel(mode) ?? transcriptModelConfig, languages.length > 0),
    isFixed: languages.length === 0,
  };

  return (
    <div className="space-y-6">
      <SettingsGroup footer={mode.speakers ? '“Tell speakers apart” is on: the text stays as it was said, and no language model changes it.' : PRESETS.find(({ id }) => id === mode.preset)?.description}>
        <SettingsRow label="Name" htmlFor="mode-name">
          <IconPicker mode={mode} onChange={(icon) => change({ icon })} />
          <Input id="mode-name" value={name.text} maxLength={40} onChange={(event) => name.change(event.target.value)} onBlur={name.leave} className="w-56" />
        </SettingsRow>
        <SettingsRow label="Preset" htmlFor="mode-preset">
          <Select value={mode.preset} onValueChange={(preset) => changePreset(preset as Preset)}>
            <SelectTrigger id="mode-preset" className="w-56"><SelectValue /></SelectTrigger>
            <SelectContent>{PRESETS.map((preset) => <SelectItem key={preset.id} value={preset.id}>{preset.name}</SelectItem>)}</SelectContent>
          </Select>
        </SettingsRow>
        {hasModel && mode.preset === 'message' && (
          <SettingsRow label="Corrections" description={POLISH_ABOUT[mode.polish]}>
            <Tabs value={mode.polish} onValueChange={(polish) => change({ polish: polish as Polish })}>
              <TabsList aria-label="Corrections">{POLISH.map(([id, name]) => <TabsTrigger key={id} value={id}>{name}</TabsTrigger>)}</TabsList>
            </Tabs>
          </SettingsRow>
        )}
        {hasModel && hasTone(mode.preset) && (
          <SettingsRow label="Tone" htmlFor="mode-tone" description={<>{TONE_ABOUT[tone]}<span className="block text-ink-soft">“{TONE_EXAMPLE[tone]}”</span></>}>
            <StepSlider id="mode-tone" aria-describedby="mode-tone-about" steps={TONES} value={tone} disabled={isLight} onValueChange={(next) => change({ tone: next })} />
          </SettingsRow>
        )}
        {hasModel && mode.preset === 'mail' && (
          <SettingsRow label="Always greet and close" htmlFor="mode-greets" description="Also if you did not say it. Every dictation gets both, so use another mode for a part of a mail.">
            <Switch id="mode-greets" aria-describedby="mode-greets-about" checked={mode.always_greets} onCheckedChange={(always_greets) => change({ always_greets })} />
          </SettingsRow>
        )}
        {hasModel && mode.preset === 'mail' && mode.always_greets && (
          <SettingsRow label="Name below the closing" htmlFor="mode-closing" description="The language model gets it. Leave it empty if your mail program adds a signature.">
            <Input id="mode-closing" aria-describedby="mode-closing-about" value={closingName.text} maxLength={80} onChange={(event) => closingName.change(event.target.value)} onBlur={closingName.leave} className="w-56" />
          </SettingsRow>
        )}
        {hasModel && mode.preset === 'custom' && (
          <SettingsBlock className="space-y-2">
            <label htmlFor="mode-instructions">Instructions</label>
            <Textarea
              id="mode-instructions" rows={5} value={instructions.text} onChange={(event) => instructions.change(event.target.value)}
              onBlur={instructions.leave}
              placeholder="For example: translate into English and keep it informal." aria-describedby="mode-instructions-about"
            />
            <p id="mode-instructions-about" className="text-xs text-ink-muted">
              Your words are the “dictation”. What is switched on below can be named too: “application”, “selected text”, “copied text”. The language model
              reads it, but does not do what it asks for.
            </p>
          </SettingsBlock>
        )}
      </SettingsGroup>

      {hasModel && (mode.preset === 'custom' || mode.preset === 'super') && (
        <SettingsGroup
          title="Context" description="What the language model may see besides your words"
          footer="What it has seen is also kept with the dictation in the history, until that is deleted."
        >
          {CONTEXT.filter(({ id }) => isChoice(id, mode)).map(({ id, label, description }) => (id === 'window' && question === 'open' ? (
            <SettingsBlock key={id} className="space-y-2">
              <p className="font-medium">Should it also see the text around the cursor?</p>
              <p className="text-xs text-ink-muted">
                {description} This helps to spell names right, such as those of the people in a chat.{' '}
                {isClaude ? 'It is sent to Anthropic through your Claude account.' : languageModelAbout(mode)} You can change this here at any time.
              </p>
              <div className="flex gap-2">
                <Button variant="outline" onClick={() => { setQuestion('answered'); void change({ context: { ...mode.context, window: true } }); }}>Yes, let it see this</Button>
                <Button variant="ghost" onClick={() => setQuestion('answered')}>No</Button>
              </div>
            </SettingsBlock>
          ) : (
            <SettingsRow key={id} htmlFor={`mode-${id}`} label={label} description={description}>
              <Switch
                id={`mode-${id}`} autoFocus={id === 'window' && question === 'answered'}
                checked={mode.context[id]} onCheckedChange={(checked) => change({ context: { ...mode.context, [id]: checked } })}
              />
            </SettingsRow>
          )))}
        </SettingsGroup>
      )}

      <SettingsGroup title="Models">
        <SettingsRow label="Language" description={language.about(mode.language)}>
          <SearchSelect
            label="Language" className="w-56" placeholder="Select language" searchPlaceholder="Find a language" empty="No language found"
            value={mode.language ?? 'default'} disabled={language.isFixed && mode.language === null}
            onChange={(chosen) => change({ language: chosen === 'default' ? null : chosen })}
            options={[{ value: 'default', label: 'As in the settings' }, ...language.options(mode.language)]}
          />
        </SettingsRow>
        <VoiceModelRows value={mode.voice_model} onChange={changeVoice} />
        {chargesForWords(mode) && (
          <SettingsRow label="Send the vocabulary" htmlFor="mode-words" description={`${voiceCompany(mode)} then recognizes your words better, and charges 20% more for every dictation.`}>
            <Switch id="mode-words" aria-describedby="mode-words-about" checked={mode.paid_words} onCheckedChange={(paid_words) => change({ paid_words })} />
          </SettingsRow>
        )}
        <SettingsRow label="Live text" htmlFor="mode-live" description={liveTextAbout(mode, selectedLanguage)}>
          <Select value={mode.live_text === null ? 'default' : String(mode.live_text)} onValueChange={(live) => change({ live_text: live === 'default' ? null : live === 'true' })}>
            <SelectTrigger id="mode-live" className="w-56"><SelectValue /></SelectTrigger>
            <SelectContent>
              <SelectItem value="default">As in the settings</SelectItem>
              <SelectItem value="true">On</SelectItem>
              <SelectItem value="false">Off</SelectItem>
            </SelectContent>
          </Select>
        </SettingsRow>
        {hasModel && (
          <SettingsRow label="Language model" description={isClaude ? 'Haiku answers fastest.' : languageModelAbout(mode)}>
            <SearchSelect
              label="Language model" className="w-56" placeholder="Select model" searchPlaceholder="Find a model" empty="No model found"
              value={mode.language_model} options={languageModels.options} onOpen={languageModels.load} onChange={(language_model) => change({ language_model })}
            />
          </SettingsRow>
        )}
        {isClaude && <SettingsBlock><ClaudeCodeStatus /></SettingsBlock>}
      </SettingsGroup>

      <SettingsGroup title="Activate for apps" description="This mode is used when you dictate there. An app counts more than its kind, and a site more than its browser. Click one to tune the mode for it.">
        <Places mode={mode} others={others} language={language} onChange={onChange} />
      </SettingsGroup>

      <SettingsGroup title="More">
        <ShortcutRow
          id="mode-shortcut" label="Shortcut" description="Switches to this mode and starts a dictation. During a dictation in another mode it only switches." value={mode.shortcut} defaultValue={null}
          onChange={(shortcut) => change({ shortcut })} ownerOf={shortcutOwner} onListening={pauseAllShortcuts}
        />
        <SettingsRow label="Tell speakers apart" htmlFor="mode-speakers" description="The text becomes a transcript with “Speaker 1” and so on, without a language model. Loads a small model the first time.">
          <Switch id="mode-speakers" checked={mode.speakers} onCheckedChange={(speakers) => change({ speakers })} />
        </SettingsRow>
        <SettingsRow label="Also the sound of the Mac" htmlFor="mode-system" description="Writes down what a video or a call plays, together with your voice. Needs the permission for system audio.">
          <Switch id="mode-system" checked={mode.system_sound} onCheckedChange={(system_sound) => change({ system_sound })} />
        </SettingsRow>
        <SettingsRow label="Other sound" htmlFor="mode-sound" description={mode.system_sound ? 'It goes on, because it is written down.' : 'While you speak'}>
          <Select disabled={mode.system_sound} value={mode.other_sound ?? 'default'} onValueChange={(sound) => change({ other_sound: sound === 'default' ? null : sound as DictationMode['other_sound'] })}>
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
