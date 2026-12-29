import React from 'react';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { SettingsRow } from '@/components/ui/settings-group';
import { useDictation } from '@/contexts/DictationContext';

/** Seconds */
const KEEP_MODEL = [['10', '10 seconds'], ['60', '1 minute'], ['300', '5 minutes'], ['900', '15 minutes'], ['3600', '1 hour']];

/** How long a model on this computer stays in the memory */
export function KeepModelRow() {
  const { overview, changeSettings } = useDictation();
  if (!overview) return null;
  return (
    <SettingsRow htmlFor="keep-model" label="Keep the model ready" description="The voice model and the built-in language model, which writes summaries too. A loaded model answers faster, and needs memory.">
      <Select value={String(overview.settings.keep_model_seconds)} onValueChange={(seconds) => changeSettings({ keep_model_seconds: Number(seconds) })}>
        <SelectTrigger id="keep-model" className="w-48"><SelectValue /></SelectTrigger>
        <SelectContent>{KEEP_MODEL.map(([seconds, name]) => <SelectItem key={seconds} value={seconds}>{name}</SelectItem>)}</SelectContent>
      </Select>
    </SettingsRow>
  );
}
