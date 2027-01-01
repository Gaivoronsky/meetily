import React, { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { SettingsGroup, SettingsRow } from '@/components/ui/settings-group';
import { importedInWords, type FoundDictations as Found, type ImportedDictations } from '@/lib/dictation';
import { FoundDictations } from './FoundDictations';

interface Script {
  path: string | null;
  /** Why it cannot run, or why its last run has failed */
  problem: string | null;
}

/** What goes to other programs and what comes from them, see src-tauri/src/dictation/script.rs and import.rs */
export function OtherPrograms() {
  const [script, setScript] = useState<Script | null>(null);
  const [isImporting, setIsImporting] = useState(false);
  const [found, setFound] = useState<Found | null>(null);
  const [isAsking, setIsAsking] = useState(false);
  useEffect(() => {
    invoke<Script>('get_dictation_script').then(setScript).catch((error) => setScript({ path: null, problem: String(error) }));
  }, []);

  /** Rust asks for the file, so that nothing else can choose one */
  const change = async (command: 'choose_dictation_script' | 'forget_dictation_script') => {
    try {
      setScript(await invoke<Script>(command));
    } catch (error) {
      toast.error('Could not change the script', { description: String(error) });
    }
  };
  const importing = async (step: () => Promise<void>) => {
    setIsImporting(true);
    try {
      await step();
    } catch (error) {
      setIsAsking(false);
      toast.error('Could not import the dictations', { description: String(error), duration: 10_000 });
    } finally {
      setIsImporting(false);
    }
  };
  /** Rust keeps the texts until the question is answered */
  const readOld = (fromFolder: boolean) => importing(async () => {
    const next = await invoke<Found | null>('read_old_dictations', { fromFolder });
    if (next) setFound(next);
    setIsAsking(next !== null);
  });
  const addFound = () => importing(async () => {
    const count = await invoke<ImportedDictations>('import_dictations');
    setIsAsking(false);
    toast.success(...importedInWords(count));
  });
  const forgetFound = () => {
    setIsAsking(false);
    invoke('forget_old_dictations').catch((error) => console.error('Failed to forget the dictations of a file:', error));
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
        description="From a file of another program: CSV, JSON or the database of Wispr Flow. Or from the folder “recordings” of Superwhisper. You see what is in it before anything is added. Only the texts come, without the sound, and each only once."
      >
        <Button variant="outline" aria-label="Import a file" disabled={isImporting} onClick={() => readOld(false)}>File...</Button>
        <Button variant="outline" aria-label="Import a folder" disabled={isImporting} onClick={() => readOld(true)}>Folder...</Button>
      </SettingsRow>
      <FoundDictations found={found} isOpen={isAsking} isBusy={isImporting} onAdd={addFound} onCancel={forgetFound} />
    </SettingsGroup>
  );
}
