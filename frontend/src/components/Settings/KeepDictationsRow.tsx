import React, { useState } from 'react';
import { ConfirmationModal } from '@/components/ConfirmationModel/confirmation-modal';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { SettingsRow } from '@/components/ui/settings-group';
import type { DictationSettings } from '@/lib/dictation';

const KEEP = [['0', 'Forever'], ['1', '1 day'], ['7', '1 week'], ['14', '2 weeks'], ['30', '1 month'], ['182', '6 months'], ['365', '1 year']];

interface KeepDictationsRowProps {
  settings: DictationSettings;
  onChange: (choice: Partial<DictationSettings>) => void;
}

/** After how many days dictations are deleted */
export function KeepDictationsRow({ settings, onChange }: KeepDictationsRowProps) {
  /** Waits for a yes, because it deletes dictations */
  const [shorterDays, setShorterDays] = useState<number | null>(null);
  const keepDays = String(settings.keep_days ?? 0);
  const chooseKeepDays = (days: number) => {
    if (days > 0 && days < (settings.keep_days ?? Infinity)) setShorterDays(days);
    else onChange({ keep_days: days || null });
  };

  return (
    <>
      <SettingsRow htmlFor="keep-days" label="Keep dictations" description="Older ones are deleted with their sound. Meetings stay.">
        <Select value={keepDays} onValueChange={(days) => chooseKeepDays(Number(days))}>
          <SelectTrigger id="keep-days" className="w-48"><SelectValue /></SelectTrigger>
          <SelectContent>{KEEP.map(([days, name]) => <SelectItem key={days} value={days}>{name}</SelectItem>)}</SelectContent>
        </Select>
      </SettingsRow>
      <ConfirmationModal
        isOpen={shorterDays !== null} onCancel={() => setShorterDays(null)}
        onConfirm={() => { onChange({ keep_days: shorterDays }); setShorterDays(null); }}
        text={`Dictations older than ${KEEP.find(([days]) => days === String(shorterDays))?.[1] ?? ''} will be deleted now, with their sound. This cannot be undone.`}
      />
    </>
  );
}
