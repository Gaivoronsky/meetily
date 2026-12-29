import React from 'react';
import { SearchSelect } from '@/components/SearchSelect';
import { Button } from '@/components/ui/button';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { SettingsBlock, SettingsRow } from '@/components/ui/settings-group';
import { Textarea } from '@/components/ui/textarea';
import { useDraft } from '@/hooks/useDraft';
import { AS_IN_THE_MODE, CATEGORIES, hasTone, isTuned, LONGEST_ADDITION, POLISH, TONES, tuningAt, usesModel, withTuning, type DictationMode, type Tuning } from '@/lib/dictation';

/** What the languages of a mode depend on is known to its editor */
export interface LanguageChoice {
  /** Besides the usual one. A chosen one is there too if the voice model does not know it. */
  options: (chosen: string | null) => Array<{ value: string; label: string; hint?: string }>;
  about: (chosen: string | null) => string | undefined;
  /** The voice model is not told one */
  isFixed: boolean;
}

const USUAL = { value: 'mode', label: 'As in the mode' };
const ON_OFF: Array<['true' | 'false', string]> = [['true', 'On'], ['false', 'Off']];

interface ChoiceProps<T extends string> { id: string; value: T | null; options: Array<[T, string]>; disabled?: boolean; onChange: (value: T | null) => void }

function Choice<T extends string>({ id, value, options, disabled, onChange }: ChoiceProps<T>) {
  return (
    <Select value={value ?? USUAL.value} disabled={disabled} onValueChange={(next) => onChange(next === USUAL.value ? null : next as T)}>
      <SelectTrigger id={id} className="w-56"><SelectValue /></SelectTrigger>
      <SelectContent>
        <SelectItem value={USUAL.value}>{USUAL.label}</SelectItem>
        {options.map(([option, name]) => <SelectItem key={option} value={option}>{name}</SelectItem>)}
      </SelectContent>
    </Select>
  );
}

const toText = (value: boolean | null) => (value === null ? null : value ? 'true' : 'false');
const toSwitch = (value: string | null) => (value === null ? null : value === 'true');

interface PlaceTuningProps {
  mode: DictationMode;
  /** One of its apps, sites or categories */
  place: string;
  name: string;
  language: LanguageChoice;
  onChange: (mode: DictationMode) => Promise<boolean>;
}

/** What can be different at one place of a mode. What would be another mode is not here: the preset, the models, and what they see. */
export function PlaceTuning({ mode, place, name, language, onChange }: PlaceTuningProps) {
  // "In Slack", but "in all messengers"
  const where = CATEGORIES.some(({ id }) => id === place) ? `${name[0].toLowerCase()}${name.slice(1)}` : name;
  const tuning = tuningAt(mode, place);
  const change = (part: Partial<Tuning>) => onChange(withTuning(mode, place, part));
  const instructions = useDraft(tuning.instructions, (text) => change({ instructions: text }), { clean: (text) => text.trim() });
  const hasModel = usesModel(mode);
  // The words stay then, and with them the tone
  const isLight = mode.preset === 'message' && (tuning.polish ?? mode.polish) === 'light';
  const isLanguageFixed = language.isFixed && tuning.language === null;
  return (
    <div role="group" aria-label={`In ${where}`} className="duration-150 ease-out animate-in fade-in-50 [&>*+*]:border-t">
      <SettingsRow label={<span className="font-medium">In {where}</span>} description="Only what you choose here is different there.">
        {isTuned(mode, place) && <Button variant="outline" onClick={() => change(AS_IN_THE_MODE)}>All as in the mode</Button>}
      </SettingsRow>
      {hasModel && mode.preset === 'message' && (
        <SettingsRow label="Corrections" htmlFor="tuning-polish"><Choice id="tuning-polish" value={tuning.polish} options={POLISH} onChange={(polish) => change({ polish })} /></SettingsRow>
      )}
      {hasModel && hasTone(mode.preset) && (
        <SettingsRow label="Tone" htmlFor="tuning-tone" description={isLight && 'With light corrections your own tone stays.'}>
          <Choice id="tuning-tone" value={tuning.tone} options={TONES} disabled={isLight} onChange={(tone) => change({ tone })} />
        </SettingsRow>
      )}
      <SettingsRow label="Language" description={(isLanguageFixed || tuning.language !== null) && language.about(tuning.language)}>
        <SearchSelect
          label={`Language in ${where}`} className="w-56" placeholder="Select language" searchPlaceholder="Find a language" empty="No language found"
          value={tuning.language ?? USUAL.value} disabled={isLanguageFixed} options={[USUAL, ...language.options(tuning.language)]}
          onChange={(chosen) => change({ language: chosen === USUAL.value ? null : chosen })}
        />
      </SettingsRow>
      <SettingsRow label="Insert the text" htmlFor="tuning-paste">
        <Choice id="tuning-paste" value={toText(tuning.auto_paste)} options={ON_OFF} onChange={(paste) => change({ auto_paste: toSwitch(paste) })} />
      </SettingsRow>
      <SettingsRow label="Fit the first letter" htmlFor="tuning-capital">
        <Choice id="tuning-capital" value={toText(tuning.fit_capital)} options={ON_OFF} onChange={(fit) => change({ fit_capital: toSwitch(fit) })} />
      </SettingsRow>
      {hasModel && (
        <SettingsBlock className="space-y-2">
          <label htmlFor="tuning-instructions">Also tell the language model</label>
          <Textarea
            id="tuning-instructions" rows={2} maxLength={LONGEST_ADDITION} value={instructions.text} onChange={(event) => instructions.change(event.target.value)}
            onBlur={instructions.leave} placeholder="For example: no greeting, and at most three sentences." aria-describedby="tuning-instructions-about"
          />
          <p id="tuning-instructions-about" className="text-xs text-ink-muted">Added to the task of the mode, only in {where}. At most {LONGEST_ADDITION} letters.</p>
        </SettingsBlock>
      )}
    </div>
  );
}
