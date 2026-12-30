import { invoke } from '@tauri-apps/api/core';
import { cohereModelName } from './cohere';
import { getModelDisplayName } from './parakeet';
import { isTwice, MOUSE_BUTTONS, shortcutName, SINGLE_KEYS } from './shortcut';
import type { MeetingSpeaker } from './speakers';

/** The same shapes as in src-tauri/src/dictation */
export type Preset = 'voice_to_text' | 'message' | 'mail' | 'note' | 'super' | 'custom';
export type OtherSound = 'keep' | 'pause' | 'muffle' | 'lower' | 'mute';
export type Tone = 'casual' | 'relaxed' | 'neutral' | 'polite' | 'formal';
export type Polish = 'light' | 'standard' | 'heavy';

/** What is different at one place of a mode. Null: as in the mode */
export interface Tuning {
  /** This, `polish` and `instructions` count only for presets that have them */
  tone: Tone | null;
  polish: Polish | null;
  language: string | null;
  auto_paste: boolean | null;
  fit_capital: boolean | null;
  /** Added to the task of the language model, at most LONGEST_ADDITION letters */
  instructions: string;
}

export interface DictationMode {
  id: string;
  name: string;
  preset: Preset;
  instructions: string;
  /** Only of messages, mails and notes */
  tone: Tone;
  /** Only of messages */
  polish: Polish;
  /** Only of mails: a greeting and a closing also if they were not said */
  always_greets: boolean;
  /** Stands below such a closing */
  closing_name: string;
  /** `window` counts only together with `application` */
  context: { application: boolean; window: boolean; copied_text: boolean; selected_text: boolean };
  /** Null: as in the transcription settings */
  language: string | null;
  /** "deepgram/nova-3" or "localWhisper/small" for example. Null: the model of the transcription settings, on this Mac */
  voice_model: string | null;
  /** Send the vocabulary also to a company that charges extra for it */
  paid_words: boolean;
  /** Words in the window while the user speaks. Null: as in the settings of the window */
  live_text: boolean | null;
  /** A model of Claude Code, SUMMARY_MODEL, or a provider of the summary settings and its model: "ollama/gemma3:4b" */
  language_model: string;
  /** Bundle identifiers */
  apps: string[];
  /** Hosts */
  sites: string[];
  /** Tell apart who speaks. The text is a transcript then, without a language model */
  speakers: boolean;
  /** Also write down what the computer plays */
  system_sound: boolean;
  /** Kinds of programs and sites */
  categories: Category[];
  /** One of MODE_ICONS. Null: the one of the preset */
  icon: string | null;
  shortcut: string | null;
  /** Null: as in the settings of dictation */
  other_sound: OtherSound | null;
  auto_paste: boolean | null;
  fit_capital: boolean;
  /** By place: one of the apps, sites or categories */
  tunings: Record<string, Tuning>;
}

/** As in src-tauri/src/dictation/categories.rs */
export const CATEGORIES = [
  { id: 'mail', name: 'All mail programs' }, { id: 'messages', name: 'All messengers' }, { id: 'assistants', name: 'All AI chats' },
  { id: 'writing', name: 'All text editors' }, { id: 'code', name: 'All code editors' }, { id: 'terminal', name: 'All terminals' },
  { id: 'browser', name: 'All browsers' }, { id: 'social', name: 'All social networks' }, { id: 'design', name: 'All design programs' },
] as const;
export type Category = typeof CATEGORIES[number]['id'];

/** Below the settings that press Return after a text */
export const WITHOUT_RETURN = 'After a text of a language model, Return is not pressed in terminals, code editors and AI chats, or where Tandem cannot tell what the program or the page is. If a mode without one hears the Mac or several speakers, it is pressed only in mail, messengers, social networks and programs for writing.';

export interface DictationModes { active: string; modes: DictationMode[] }

export interface DictationSettings {
  shortcut: string | null;
  /** One more key for the same, that works alone. See lib/shortcut.ts. With a toggle_key it only talks while it is held */
  push_to_talk: string | null;
  /** A key that only starts and stops. It can be that of push_to_talk, pressed twice */
  toggle_key: string | null;
  /** And a button of the mouse */
  mouse_button: string | null;
  change_mode: string | null;
  /** Answers Claude Code by voice, while its card is on the screen */
  answer: string | null;
  /** Ends a dictation without a text */
  cancel: string | null;
  /** Ends a dictation, inserts the text and presses Return */
  send: string | null;
  /** One more key for the same, as toggle_key or push_to_talk. If it is the same key, one press ends the dictation and two also send it */
  send_key: string | null;
  /** The same if Shift is held when the text is inserted */
  shift_sends: boolean;
  effects: 'off' | 'soft' | 'classic' | 'mechanical';
  volume: number;
  other_sound: OtherSound;
  auto_paste: boolean;
  /** The window keeps the text until it is closed */
  window_stays: boolean;
  /** Key by key, for programs that take no paste */
  types_text: boolean;
  keep_clipboard: boolean;
  clipboard_history: boolean;
  /** Left Shift twice starts a dictation, and holding it draws on the screen */
  draws: boolean;
  /** Links such as tandem://record may start and stop dictations */
  allow_links: boolean;
  /** The user has answered whether they may, so no link asks again */
  links_asked: boolean;
  keep_days: number | null;
  /** How long the model on this Mac stays in the memory after its last use */
  keep_model_seconds: number;
  raises_microphone: boolean;
  /** A voice model does not get pauses of more than 2 seconds */
  shortens_pauses: boolean;
  /** Quiet speech gets louder before a voice model hears it */
  evens_loudness: boolean;
  /** Names. The first one that is there is used, if none is chosen for recordings. For meetings too */
  starred_microphones: string[];
  hidden_microphones: string[];
  /** The voice and language models that come first in the lists of a mode, with the IDs that the mode has */
  starred_models: string[];
  /** A click on the icon in the menu bar dictates, the right button opens the menu */
  menu_bar_dictates: boolean;
  shows_in_dock: boolean;
}

export interface DictationKeys {
  shortcut: string;
  /** Speak while it is held. Otherwise it is pressed at the start and at the end */
  isHeld: boolean;
}

/** What the user presses to dictate, or null if there is nothing. An own choice goes first, if macOS lets Tandem hear it. */
export function dictationKeys({ settings, trusted }: { settings: Pick<DictationSettings, 'shortcut' | 'push_to_talk' | 'toggle_key' | 'mouse_button'>; trusted: boolean }): DictationKeys | null {
  const { push_to_talk: held, toggle_key: toggle } = settings;
  // To press a key twice and hold it is hard to explain
  const extra = toggle && (!held || isTwice(held)) ? toggle : held;
  const shortcut = (trusted && extra) || settings.shortcut || extra || settings.mouse_button;
  return shortcut ? { shortcut, isHeld: shortcut === held && SINGLE_KEYS.includes(shortcut) } : null;
}

/** "hold Right Command and speak. Let go to insert the text." */
export function howToDictate({ shortcut, isHeld }: DictationKeys): string {
  const name = MOUSE_BUTTONS.includes(shortcut) ? `the ${shortcutName(shortcut).toLowerCase()}` : shortcutName(shortcut);
  return isHeld
    ? `hold ${name} and speak. Let go to insert the text.`
    : `press ${name} and speak. Press it ${isTwice(shortcut) ? 'twice ' : ''}again to insert the text.`;
}

export interface VocabularyEntry {
  word: string;
  replacement: string | null;
  /** Claude has made this replacement. An entry that the user saves loses this. */
  by_claude?: boolean;
}

/** What Claude has done with a word, see src-tauri/src/dictation/by_claude.rs */
export interface ClaudeChange {
  /** Null if the word is new */
  before: VocabularyEntry | null;
  /** Null if Claude has removed it. It can also have added the word again without a replacement. */
  after: VocabularyEntry | null;
  at: string;
}

export interface Dictation {
  id: string;
  created_at: string;
  raw_text: string;
  result: string | null;
  /** Why there is no text, or no text from Claude. PENDING while it is being written. */
  error: string | null;
  mode_name: string;
  app_id: string | null;
  app_name: string | null;
  duration_ms: number;
  voice_ms: number;
  language_ms: number | null;
  words: number;
  voice_model: string | null;
  language_model: string | null;
  /** What the language model was asked, with the context */
  prompt: string | null;
  /** JSON, see segmentsOf */
  segments: string | null;
  /** The text of another program. It has no sound */
  imported: boolean;
  /** Of Tandem, when it has written the text. Older and imported ones have none */
  app_version: string | null;
  /** The mode was another one at this place than usually */
  tuned: boolean;
}

/** How many of them there were. As in src-tauri/src/dictation/import.rs */
export interface ImportedDictations {
  added: number;
  /** Were there already */
  known: number;
  /** Older than dictations are kept */
  too_old: number;
  /** Not readable, or without a text or a time */
  unusable: number;
}

/** What a file or a folder has, before anything of it is in the history. As in src-tauri/src/dictation/import.rs */
export interface FoundDictations {
  /** What an import would do */
  count: ImportedDictations;
  /** Of the new ones */
  first: string | null;
  last: string | null;
  /** The beginning of the last one */
  example: string | null;
  /** Which column or field was taken for what. A folder has none */
  columns: Array<{ part: 'text' | 'spoken' | 'time' | 'program' | 'mode' | 'length'; name: string }>;
}

export const dictationsInWords = (count: number) => `${count.toLocaleString('en-US')} ${count === 1 ? 'dictation' : 'dictations'}`;

/** What does not come and why, or nothing if all come */
export function leftOutInWords({ known, too_old, unusable }: ImportedDictations): string | undefined {
  const rest = [
    known > 0 && `${known} ${known === 1 ? 'was' : 'were'} there already.`,
    too_old > 0 && `${too_old} ${too_old === 1 ? 'is' : 'are'} older than you keep dictations.`,
    unusable > 0 && `${unusable} had no text or no time, or could not be read.`,
  ];
  return rest.filter(Boolean).join(' ') || undefined;
}

/** The title of a message, and what did not come and why */
export const importedInWords = (count: ImportedDictations): [string, { description?: string }] => (
  [`${dictationsInWords(count.added)} imported`, { description: leftOutInWords(count) }]
);

export interface DictationSegment {
  /** Seconds from the start of the sound */
  start: number;
  end: number;
  text: string;
  /** "1", "2" and so on, if the mode tells speakers apart */
  speaker: string | null;
  /** Given by the user */
  name?: string;
}

/** The sentences with their times. Older dictations have none. */
export function segmentsOf(dictation: Pick<Dictation, 'segments'>): DictationSegment[] {
  try {
    return JSON.parse(dictation.segments ?? '[]') as DictationSegment[];
  } catch {
    return [];
  }
}

/** The key that a speaker would have in a meeting, so that both look the same */
export const speakerKey = (speaker: string) => `spk_${Number(speaker) - 1}`;
const speakerNumber = (key: string) => String(Number(key.slice('spk_'.length)) + 1);

/** Everybody who speaks in a dictation, in the order in which they begin */
export function speakersIn(segments: DictationSegment[]): MeetingSpeaker[] {
  const speakers = new Map<string, MeetingSpeaker>();
  for (const { speaker, name, start, end } of segments) {
    if (!speaker) continue;
    const key = speakerKey(speaker);
    const known = speakers.get(key) ?? { key, name: name ?? null, seconds: 0, person_id: null };
    speakers.set(key, { ...known, seconds: known.seconds + end - start });
  }
  return [...speakers.values()];
}

/** Both change the text too. Written again, a dictation has other speakers, without names. */
export const DictationSpeakersAPI = {
  rename: (id: string, key: string, name: string) => invoke<Dictation>('rename_dictation_speaker', { id, speaker: speakerNumber(key), name }),
  merge: (id: string, from: string, into: string) => invoke<Dictation>('merge_dictation_speakers', { id, from: speakerNumber(from), into: speakerNumber(into) }),
};

/** Which sentence is said at this second, or -1 before the first one. In a pause it is still the last one. */
export const segmentAt = (segments: Array<Pick<DictationSegment, 'start'>>, second: number): number =>
  segments.findLastIndex(({ start }) => start <= second);

export const PRESETS: Array<{ id: Preset; name: string; description: string }> = [
  { id: 'message', name: 'Message', description: 'Removes filler words and false starts, and corrects as much as you choose.' },
  { id: 'voice_to_text', name: 'Voice to text', description: 'Writes what you say, without a language model.' },
  { id: 'mail', name: 'Mail', description: 'Corrects the grammar, and puts greeting, paragraphs and closing on their own lines.' },
  { id: 'note', name: 'Note', description: 'Makes short paragraphs, and a list where you count things up. A longer note gets its main points as a list, and the tasks at the end.' },
  { id: 'super', name: 'Super', description: 'Fits the text to the program, and changes selected text as you say. It sees the program, selected and copied text, which are also kept in the history.' },
  { id: 'custom', name: 'Custom', description: 'Follows your own instructions. They can also translate, shorten or answer what you say.' },
];

/** The models with a star in the order of their stars, and then the others as they were */
export function starredFirst<T>(models: T[], starred: string[] = [], idOf: (model: T) => string): T[] {
  const place = (model: T) => (starred.includes(idOf(model)) ? starred.indexOf(idOf(model)) : starred.length);
  return [...models].sort((one, other) => place(one) - place(other));
}

/** As in the transcription settings */
const LOCAL_ENGINES: Record<string, string> = { localWhisper: 'Whisper', parakeet: 'Parakeet', tinyasr: 'TinyASR', cohere: 'Cohere' };
/** The model on this Mac that a mode has of its own, or null */
export function localModel({ voice_model }: Pick<DictationMode, 'voice_model'>): { provider: string; model: string } | null {
  const [provider, ...model] = (voice_model ?? '').split('/');
  return provider in LOCAL_ENGINES ? { provider, model: model.join('/') } : null;
}
/** "Whisper small" for example */
export function localModelName(mode: Pick<DictationMode, 'voice_model'>): string | null {
  const own = localModel(mode);
  return own && `${LOCAL_ENGINES[own.provider]} ${own.provider === 'cohere' ? cohereModelName(own.model) : getModelDisplayName(own.model)}`;
}

/** Whether its company wants 20% more for a dictation with the vocabulary. As in src-tauri/src/dictation/cloud.rs */
export const chargesForWords = (mode: Pick<DictationMode, 'voice_model'>) => mode.voice_model?.startsWith('elevenLabs/') ?? false;

const VOICE_COMPANIES: Record<string, string> = { deepgram: 'Deepgram', elevenLabs: 'ElevenLabs', openai: 'OpenAI', groq: 'Groq' };
/** The company that gets the sound, or null if it stays on this Mac */
export const voiceCompany = (mode: Pick<DictationMode, 'voice_model'>): string | null => {
  const provider = mode.voice_model?.split('/')[0];
  return provider && !localModel(mode) ? VOICE_COMPANIES[provider] ?? provider : null;
};

/** The company that gets the sound while the user still speaks, if the live text is on. As in src-tauri/src/dictation/stream.rs */
export const liveCompany = (mode: Pick<DictationMode, 'voice_model' | 'speakers' | 'system_sound'>): string | null =>
  /^(deepgram|elevenLabs)\//.test(mode.voice_model ?? '') && !mode.speakers && !mode.system_sound ? voiceCompany(mode) : null;

/** In the order of the slider */
export const TONES: Array<[Tone, string]> = [['casual', 'Casual'], ['relaxed', 'Relaxed'], ['neutral', 'As spoken'], ['polite', 'Polite'], ['formal', 'Formal']];
export const POLISH: Array<[Polish, string]> = [['light', 'Light'], ['standard', 'Standard'], ['heavy', 'Heavy']];
export const hasTone = (preset: Preset) => preset === 'message' || preset === 'mail' || preset === 'note';
export const presetName = (preset: Preset) => PRESETS.find(({ id }) => id === preset)?.name ?? preset;
/** Instead of a model of Claude Code: the one that writes the summaries */
export const SUMMARY_MODEL = 'summary';
/** Whether a language model writes the text */
export const usesModel = (mode: Pick<DictationMode, 'preset' | 'speakers'>) => mode.preset !== 'voice_to_text' && !mode.speakers;

const NO_CONTEXT = { application: false, window: false, copied_text: false, selected_text: false };
const ALL_CONTEXT = { application: true, copied_text: true, selected_text: true };

/** Another preset. The name follows it until the user has chosen an own one. */
export function withPreset(mode: DictationMode, preset: Preset): DictationMode {
  const hasPresetName = PRESETS.some(({ name }) => name === mode.name);
  return {
    ...mode,
    preset,
    name: hasPresetName ? presetName(preset) : mode.name,
    // The window has more to tell than most people expect, so it is a choice of its own
    context: preset === 'super' ? { ...ALL_CONTEXT, window: mode.context.window } : preset === 'custom' ? mode.context : NO_CONTEXT,
    instructions: preset === 'custom' && !mode.instructions
      ? 'Correct spelling, punctuation and grammar. Keep my words and my tone.'
      : mode.instructions,
  };
}

export function newMode(preset: Preset, id: string = crypto.randomUUID()): DictationMode {
  return withPreset({
    // Only mails greet. A mode of an earlier version that becomes one keeps its own choice.
    id, name: presetName(preset), preset, instructions: '', tone: 'neutral', polish: 'standard', always_greets: true, closing_name: '',
    context: NO_CONTEXT, language: null, language_model: 'haiku',
    voice_model: null, paid_words: false, live_text: null, speakers: false, system_sound: false, icon: null, categories: [], apps: [], sites: [], shortcut: null, other_sound: null, auto_paste: null, fit_capital: true, tunings: {},
  }, preset);
}

/** Takes apps, sites and kinds out of a mode, with what is tuned there */
export function withoutPlaces(mode: DictationMode, places: string[]): DictationMode {
  const isLeft = (place: string) => !places.includes(place);
  return {
    ...mode,
    apps: mode.apps.filter(isLeft),
    sites: mode.sites.filter(isLeft),
    categories: mode.categories.filter(isLeft),
    tunings: Object.fromEntries(Object.entries(mode.tunings).filter(([place]) => isLeft(place))),
  };
}

export const placesOf = ({ apps, sites, categories }: DictationMode): string[] => [...apps, ...sites, ...categories];

/** Saves a mode. Its programs and sites belong to no other mode any more, because only one can be used there. */
export function replaceMode(modes: DictationMode[], next: DictationMode): DictationMode[] {
  return modes.map((mode) => (mode.id === next.id ? next : withoutPlaces(mode, placesOf(next))));
}

/** A copy for something else, so without what can belong to only one mode */
export function copyMode(mode: DictationMode, id: string = crypto.randomUUID()): DictationMode {
  return { ...withoutPlaces(mode, placesOf(mode)), id, name: `${mode.name} copy`.slice(0, 40), shortcut: null };
}

/** As in src-tauri/src/dictation/modes.rs */
export const LONGEST_ADDITION = 500;
export const AS_IN_THE_MODE: Tuning = { tone: null, polish: null, language: null, auto_paste: null, fit_capital: null, instructions: '' };

export const tuningAt = (mode: DictationMode, place: string): Tuning => ({ ...AS_IN_THE_MODE, ...mode.tunings[place] });

/** Whether something is different there. What the preset does not have does not count. */
export function isTuned(mode: DictationMode, place: string): boolean {
  const { tone, polish, instructions, ...others } = tuningAt(mode, place);
  const ofModel = [instructions !== '', tone !== null && hasTone(mode.preset), polish !== null && mode.preset === 'message'];
  return Object.values(others).some((value) => value !== null) || (usesModel(mode) && ofModel.includes(true));
}

/** Nothing is left of a tuning that is as the mode */
export function withTuning(mode: DictationMode, place: string, change: Partial<Tuning>): DictationMode {
  const { [place]: _, ...tunings } = mode.tunings;
  const next = { ...tuningAt(mode, place), ...change };
  const isDifferent = Object.values(next).some((value) => value !== null && value !== '');
  return { ...mode, tunings: isDifferent ? { ...tunings, [place]: next } : tunings };
}

/** "https://Mail.Google.com/mail/u/0" as "mail.google.com", or null if it is no address of a site */
export function siteHost(text: string): string | null {
  const trimmed = text.trim();
  if (!trimmed || /\s/.test(trimmed)) return null;
  try {
    const host = new URL(/^[a-z]+:\/\//i.test(trimmed) ? trimmed : `https://${trimmed}`).hostname.replace(/^www\./, '');
    return host.includes('.') || host === 'localhost' ? host : null;
  } catch {
    return null;
  }
}

/** As in src-tauri/src/dictation/history.rs */
export const PENDING = 'pending';

/** Stands in the text for a picture of the screen, see src-tauri/src/dictation/pictures.rs */
export const hasPictures = (dictation: Pick<Dictation, 'raw_text'>) => /\[image \d+\]/i.test(dictation.raw_text);

/** What was inserted */
export const dictationText = (dictation: Pick<Dictation, 'raw_text' | 'result'>) => dictation.result ?? dictation.raw_text;

/** "just now", "13m ago", "2h ago", "3d ago" */
export function timeAgo(date: Date, now = new Date()): string {
  const minutes = Math.floor((now.getTime() - date.getTime()) / 60_000);
  if (minutes < 1) return 'just now';
  if (minutes < 60) return `${minutes}m ago`;
  if (minutes < 24 * 60) return `${Math.floor(minutes / 60)}h ago`;
  return `${Math.floor(minutes / (24 * 60))}d ago`;
}

/** Reads quoted fields, also with line breaks. A quote whose field goes on after its end, or never ends, is only a letter. */
function readRows(source: string, separator: string): string[][] {
  const rows: string[][] = [['']];
  const ending = new RegExp(`[^\\S\\n]*(?:$|\\n|${separator})`, 'y');
  const endsAt = (index: number) => {
    ending.lastIndex = index;
    return ending.test(source);
  };
  /** Where the field was when its quote began */
  let quote: { index: number; before: string } | null = null;
  for (let index = 0; quote || index < source.length; index += 1) {
    const letter = source[index];
    const row = rows[rows.length - 1];
    const field = row.length - 1;
    if (quote) {
      if (letter === undefined || (letter === '"' && source[index + 1] !== '"' && !endsAt(index + 1))) {
        row[field] = `${quote.before}"`;
        index = quote.index;
        quote = null;
      } else if (letter !== '"') row[field] += letter;
      else if (source[index + 1] === '"') { row[field] += '"'; index += 1; }
      else quote = null;
    } else if (letter === '"' && !row[field].trim()) {
      quote = { index, before: row[field] };
      row[field] = '';
    } else if (letter === separator) row.push('');
    else if (letter === '\n') rows.push(['']);
    else row[field] += letter;
  }
  return rows;
}

/** The names that programs give to a word, and to what is written instead of it */
const WORD = /^(words?|from|phrase|term|misspelling|name)$/i;
const REPLACEMENT = /^(replacement|to|correction|text)$/i;
/** As in the files of Aqua Voice. "#general" is a word. */
const COMMENT = /^#(\s|$)/;

/**
 * A file with a word, or a word and its replacement, on each line. A replacement with a comma may stand without quotes.
 * If the first line names both columns, they can stand anywhere between others, as in the tables of other programs.
 */
export function readVocabularyCsv(text: string): VocabularyEntry[] {
  const source = text.replace(/^\uFEFF/, '').replaceAll('\r\n', '\n');
  // The first line tells the separator, but not inside of quotes. Nobody has a tab in a word.
  const firstLine = (source.split('\n').find((line) => !COMMENT.test(line)) ?? '').replace(/"[^"]*"/g, '');
  const separator = firstLine.includes('\t') ? '\t' : firstLine.includes(';') && !firstLine.includes(',') ? ';' : ',';
  const rows = readRows(source, separator).filter(([first]) => !COMMENT.test(first));
  if (rows.length === 0) return [];
  const names = rows[0].map((name) => name.trim());
  const [from, to] = [WORD, REPLACEMENT].map((column) => names.findIndex((name) => column.test(name)));
  const isUsual = from === 0 && to === 1 && !names.slice(2).some(Boolean);
  if (from >= 0 && to >= 0 && !isUsual) {
    return rows.slice(1).flatMap((fields) => (fields[from]?.trim() ? [{ word: fields[from].trim(), replacement: fields[to]?.trim() || null }] : []));
  }
  return rows.flatMap((fields, index) => {
    // Tables fill short rows with empty fields
    while (fields.length > 1 && !fields[fields.length - 1].trim()) fields.pop();
    const [word, ...rest] = fields;
    const replacement = rest.join(separator).trim();
    // "Name" alone can be a word of the user
    const isHeader = index === 0 && (replacement ? WORD.test(word.trim()) && REPLACEMENT.test(replacement) : /^(words?|from|phrase|term)$/i.test(word.trim()));
    return word.trim() && !isHeader ? [{ word: word.trim(), replacement: replacement || null }] : [];
  });
}

/** Lists of words, or of objects such as `{"from": "...", "to": "..."}`, also inside of an object. Null if it is no JSON. */
function readVocabularyJson(text: string): VocabularyEntry[] | null {
  let whole: unknown;
  try {
    whole = JSON.parse(text);
  } catch {
    return null;
  }
  const isList = (value: unknown): value is unknown[] => Array.isArray(value);
  const lists = isList(whole) ? [whole] : Object.values(whole ?? {}).filter(isList);
  return lists.flat().flatMap((item) => {
    if (typeof item === 'string') return item.trim() ? [{ word: item.trim(), replacement: null }] : [];
    const fields = Object.entries(item ?? {}).filter((field): field is [string, string] => typeof field[1] === 'string' && field[1].trim() !== '');
    const [word, replacement] = [WORD, REPLACEMENT].map((column) => fields.find(([name]) => column.test(name))?.[1].trim());
    return word ? [{ word, replacement: replacement ?? null }] : [];
  });
}

/** Signs that nobody sees, and those that join letters or belong to an emoji. As in src-tauri/src/dictation/mode_file.rs */
const HIDDEN = /(?![\n\t])\p{Cc}|[\xad\u034f\u061c\u115f\u1160\u17b4\u17b5\u180b-\u180f\u200b\u200e\u200f\ufe00-\ufe0d\u2028-\u202e\u2060-\u206f\u2800\u3164\ufeff\uffa0\ufff0-\ufffb\u{1bca0}-\u{1bca3}\u{1d173}-\u{1d17a}\u{e0000}-\u{e0fff}]/gu;
const JOINER = /[\u200c\u200d\ufe0e\ufe0f]/;
const canJoin = (letter = '') => /[\u0600-\u08ff\u0900-\u0dff\u1000-\u109f\u1780-\u17ff]/.test(letter);
const isPicture = (letter = '') => /[©®\u203c-\u3299\u{1f000}-\u{1faff}]/u.test(letter) && !/[\p{L}\p{N}\s]/u.test(letter);

/** Of a text from somebody else, only what is seen. No look back in the expressions: WebKit does not find emoji with it. */
export function withoutHidden(text: string): string {
  const letters = [...text.replace(HIDDEN, '')];
  const isWanted = (letter: string, at: number) => {
    if (!JOINER.test(letter)) return true;
    const [first, before, after] = [letters[at - 2], letters[at - 1], letters[at + 1]];
    if (letter === '\ufe0e' || letter === '\ufe0f') return isPicture(before) || (after === '\u20e3' && /[0-9#*]/.test(before ?? ''));
    if (letter === '\u200d' && isPicture(after)) return isPicture(before) || (before === '\ufe0f' && isPicture(first));
    return canJoin(before) && canJoin(after);
  };
  return letters.filter(isWanted).join('');
}

/** Bytes of a file. Everything above is no vocabulary, as is one with more words or longer ones. */
export const LARGEST_VOCABULARY = 3 * 1024 * 1024;
export const MOST_WORDS = 5000;
const LONGEST_WORD = 200;
const LONGEST_REPLACEMENT = 10_000;

/**
 * The vocabulary of another program, whose file nobody has checked. These forms are documented:
 * Wispr Flow https://docs.wisprflow.ai/articles/8955301725-how-do-i-bulk-import-for-dictionary-and-snippets
 * Aqua Voice https://aquavoice.com/docs/cli
 */
export function readVocabulary(text: string): VocabularyEntry[] {
  const source = text.replace(/^\uFEFF/, '');
  const found = (/^\s*[[{]/.test(source) && readVocabularyJson(source)) || readVocabularyCsv(source);
  return found
    .map(({ word, replacement }) => ({ word: withoutHidden(word).trim(), replacement: (replacement && withoutHidden(replacement).trim()) || null }))
    .filter(({ word, replacement }) => word !== '' && word.length <= LONGEST_WORD && (replacement?.length ?? 0) <= LONGEST_REPLACEMENT);
}

/** Puts the changed entry where the old one was */
export function replaceEntry(entries: VocabularyEntry[], word: string, next: VocabularyEntry): VocabularyEntry[] {
  // It can have been removed meanwhile, or the new word added
  const others = entries.filter((entry) => entry.word === word || entry.word.toLowerCase() !== next.word.toLowerCase());
  return others.some((entry) => entry.word === word) ? others.map((entry) => (entry.word === word ? next : entry)) : [next, ...others];
}

/** Adds only what is not there yet. A new entry comes first. */
export function addEntries(entries: VocabularyEntry[], added: VocabularyEntry[]): VocabularyEntry[] {
  const known = new Set(entries.map(({ word }) => word.toLowerCase()));
  const fresh = added.filter(({ word }) => {
    const key = word.toLowerCase();
    if (known.has(key)) return false;
    known.add(key);
    return true;
  });
  return [...fresh, ...entries];
}
