import React, { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { SettingsGroup, SettingsRow } from '@/components/ui/settings-group';
import { importedInWords, type ImportedDictations } from '@/lib/dictation';

interface Script {
  path: string | null;
  /** Why it cannot run, or why its last run has failed */
  problem: string | null;
}

/** What goes to other programs and what comes from them, see src-tauri/src/dictation/script.rs and import.rs */
export function OtherPrograms() {
  const [script, setScript] = useState<Script | null>(null);
  const [isImporting, setIsImporting] = useState(false);
  useEffect(() => {
    invoke<Script>('get_dictation_script').then(setScript).catch((error) => setScript({ path: null, problem: String(error) }));
  }, []);

  /** Rust asks for the file, so that nothing else can choose one */
  const change = async (command: 'choose_dictation_script' | 'forget_dictation_script') => {
    try {
      setScript(await invoke<Script>(command));
    } catch (error) {
      toast.error('The script was not changed', { description: String(error) });
    }
  };
  const importOld = async (fromFolder: boolean) => {
    setIsImporting(true);
    try {
      const count = await invoke<ImportedDictations | null>('import_dictations', { fromFolder });
      if (count) toast.success(...importedInWords(count));
    } catch (error) {
      toast.error('Could not import the dictations', { description: String(error) });
    } finally {
      setIsImporting(false);
    }
  };

  return (
    <SettingsGroup title="Other programs">
      <SettingsRow
        label="Run a script after each dictation"
        description={(
          <>
            {script?.path
              ? <span className="selectable [overflow-wrap:anywhere]">{script.path}</span>
              : 'Off. A script of yours gets each text after it was inserted, as JSON on its input. What it does with it is up to the script.'}
            {script?.problem && <p className="selectable text-warn-ink [overflow-wrap:anywhere]">{script.problem}</p>}
          </>
        )}
      >
        <Button variant="outline" aria-label="Choose the script" disabled={!script} onClick={() => change('choose_dictation_script')}>{script?.path ? 'Change...' : 'Choose...'}</Button>
        {script?.path && <Button variant="outline" aria-label="Run no script" onClick={() => change('forget_dictation_script')}>Remove</Button>}
      </SettingsRow>
      <SettingsRow
        label="Import old dictations"
        description="From a file with a line of JSON for each, or from the folder “recordings” of Superwhisper. Only the texts come, without the sound, and each only once."
      >
        <Button variant="outline" aria-label="Import a file" disabled={isImporting} onClick={() => importOld(false)}>File...</Button>
        <Button variant="outline" aria-label="Import a folder" disabled={isImporting} onClick={() => importOld(true)}>Folder...</Button>
      </SettingsRow>
    </SettingsGroup>
  );
}
