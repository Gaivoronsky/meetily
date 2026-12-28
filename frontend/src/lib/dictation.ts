/** The same shapes as in src-tauri/src/dictation */
export type Preset = 'voice_to_text' | 'message' | 'mail' | 'note' | 'super' | 'custom';
export type OtherSound = 'keep' | 'pause' | 'lower' | 'mute';
export type Tone = 'casual' | 'relaxed' | 'neutral' | 'polite' | 'formal';
export type Polish = 'light' | 'standard' | 'heavy';

export interface DictationMode {
  id: string;
  name: string;
  preset: Preset;
  instructions: string;
  /** Only of messages, mails and notes */
  tone: Tone;
  /** Only of messages */
  polish: Polish;
  context: { application: boolean; copied_text: boolean; selected_text: boolean };
  /** Null: as in the transcription settings */
  language: string | null;
  language_model: string;
  /** Bundle identifiers */
  apps: string[];
  /** Hosts */
  sites: string[];
  shortcut: string | null;
  /** Null: as in the settings of dictation */
  other_sound: OtherSound | null;
  auto_paste: boolean | null;
  fit_capital: boolean;
}

export interface DictationModes { active: string; modes: DictationMode[] }

export interface DictationSettings {
  shortcut: string | null;
  push_to_talk: string | null;
  change_mode: string | null;
  /** Ends a dictation, inserts the text and presses Return */
  send: string | null;
  /** The same if Shift is held when the text is inserted */
  shift_sends: boolean;
  effects: 'off' | 'soft' | 'classic' | 'mechanical';
  volume: number;
  other_sound: OtherSound;
  auto_paste: boolean;
  keep_clipboard: boolean;
  clipboard_history: boolean;
  /** Links such as meetily://record may start and stop dictations */
  allow_links: boolean;
  keep_days: number | null;
}

export interface VocabularyEntry { word: string; replacement: string | null }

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
}

export const PRESETS: Array<{ id: Preset; name: string; description: string }> = [
  { id: 'message', name: 'Message', description: 'Removes filler words and false starts, and corrects as much as you choose.' },
  { id: 'voice_to_text', name: 'Voice to text', description: 'Writes what you say. Nothing leaves this Mac.' },
  { id: 'mail', name: 'Mail', description: 'Puts greeting, paragraphs and closing on their own lines.' },
  { id: 'note', name: 'Note', description: 'Makes short paragraphs, and a list where you count things up.' },
  { id: 'super', name: 'Super', description: 'Fits the text to the program, and changes selected text as you say.' },
  { id: 'custom', name: 'Custom', description: 'Follows your own instructions.' },
];

export const hasTone = (preset: Preset) => preset === 'message' || preset === 'mail' || preset === 'note';
export const presetName = (preset: Preset) => PRESETS.find(({ id }) => id === preset)?.name ?? preset;
export const usesClaude = (mode: Pick<DictationMode, 'preset'>) => mode.preset !== 'voice_to_text';

const NO_CONTEXT = { application: false, copied_text: false, selected_text: false };
const ALL_CONTEXT = { application: true, copied_text: true, selected_text: true };

/** Another preset. The name follows it until the user has chosen an own one. */
export function withPreset(mode: DictationMode, preset: Preset): DictationMode {
  const hasPresetName = PRESETS.some(({ name }) => name === mode.name);
  return {
    ...mode,
    preset,
    name: hasPresetName ? presetName(preset) : mode.name,
    context: preset === 'super' ? ALL_CONTEXT : preset === 'custom' ? mode.context : NO_CONTEXT,
    instructions: preset === 'custom' && !mode.instructions
      ? 'Correct spelling, punctuation and grammar. Keep my words and my tone.'
      : mode.instructions,
  };
}

export function newMode(preset: Preset, id: string = crypto.randomUUID()): DictationMode {
  return withPreset({
    id, name: presetName(preset), preset, instructions: '', tone: 'neutral', polish: 'standard', context: NO_CONTEXT, language: null, language_model: 'haiku',
    apps: [], sites: [], shortcut: null, other_sound: null, auto_paste: null, fit_capital: true,
  }, preset);
}

/** Saves a mode. Its programs and sites belong to no other mode any more, because only one can be used there. */
export function replaceMode(modes: DictationMode[], next: DictationMode): DictationMode[] {
  return modes.map((mode) => (mode.id === next.id ? next : {
    ...mode,
    apps: mode.apps.filter((app) => !next.apps.includes(app)),
    sites: mode.sites.filter((site) => !next.sites.includes(site)),
  }));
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

/** Reads quoted fields, also with line breaks. `literal` are the places of quotes that are only letters. */
function readRows(source: string, separator: string, literal: Set<number>): string[][] | { unclosed: number } {
  const rows: string[][] = [['']];
  let quote: number | null = null;
  for (let index = 0; index < source.length; index += 1) {
    const letter = source[index];
    const row = rows[rows.length - 1];
    const field = row.length - 1;
    if (quote !== null) {
      if (letter !== '"') row[field] += letter;
      else if (source[index + 1] === '"') { row[field] += '"'; index += 1; }
      else if (/^ *($|\n)/.test(source.slice(index + 1, index + 20)) || source.slice(index + 1).trimStart().startsWith(separator)) quote = null;
      // The field goes on after it, so it does not close anything
      else return { unclosed: quote };
    } else if (letter === '"' && !row[field].trim() && !literal.has(index)) {
      row[field] = '';
      quote = index;
    } else if (letter === separator) row.push('');
    else if (letter === '\n') rows.push(['']);
    else row[field] += letter;
  }
  return quote === null ? rows : { unclosed: quote };
}

/** A file with a word, or a word and its replacement, on each line. A replacement with a comma may stand without quotes. */
export function readVocabularyCsv(text: string): VocabularyEntry[] {
  const source = text.replace(/^\uFEFF/, '').replaceAll('\r\n', '\n');
  // The first line tells the separator, but not inside of quotes
  const firstLine = source.split('\n', 1)[0].replace(/"[^"]*"/g, '');
  const separator = firstLine.includes(';') && !firstLine.includes(',') ? ';' : ',';
  const literal = new Set<number>();
  let rows = readRows(source, separator, literal);
  while ('unclosed' in rows) {
    literal.add(rows.unclosed);
    rows = readRows(source, separator, literal);
  }
  return rows.flatMap((fields, index) => {
    // Tables fill short rows with empty fields
    while (fields.length > 1 && !fields[fields.length - 1].trim()) fields.pop();
    const [word, ...rest] = fields;
    const replacement = rest.join(separator).trim();
    const isHeader = index === 0 && /^(word|from)$/i.test(word.trim()) && /^(replacement|to)?$/i.test(replacement);
    return word.trim() && !isHeader ? [{ word: word.trim(), replacement: replacement || null }] : [];
  });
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
