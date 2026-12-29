import React, { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { toast } from 'sonner';
import { FolderRow } from '@/components/Settings/FolderRow';
import { JobError } from '@/components/shared/JobState';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { usePlatform } from '@/hooks/usePlatform';
import { inWords, showFormerData, type DataPlace, type DataProposal } from '@/lib/dataPlace';

interface DataFolderRowProps {
  path: string;
  onOpen: () => void;
}

/** The folder with all data. On macOS it can be moved to another disk. */
export function DataFolderRow({ path, onOpen }: DataFolderRowProps) {
  const isMac = usePlatform() === 'macos';
  const [place, setPlace] = useState<DataPlace | null>(null);
  const [isAsking, setIsAsking] = useState(false);
  /** Stays while the dialog fades out */
  const [proposal, setProposal] = useState<DataProposal | null>(null);

  useEffect(() => {
    if (!isMac) return;
    invoke<DataPlace>('get_data_place').then(setPlace).catch((error) => console.error('Failed to load the place of the data:', error));
  }, [isMac]);

  const propose = async (command: 'choose_data_folder' | 'propose_usual_data_folder') => {
    try {
      const next = await invoke<DataProposal | null>(command);
      if (!next) return;
      setProposal(next);
      setIsAsking(true);
    } catch (error) {
      toast.error('This folder cannot be used', { description: String(error), duration: 15000 });
    }
  };

  const label = 'Meetings and transcripts';
  if (!isMac) return <FolderRow label={label} path={path} onOpen={onOpen} />;
  const former = place?.former && (
    <>{place.is_former_other ? 'Other data of Meetily is in' : 'The data from before the move is still in'} <span className="selectable break-words">{place.former}</span>{' '}
      <Button variant="link" className="h-auto p-0 text-xs" onClick={showFormerData}>Show in Finder</Button></>
  );
  return (
    <>
      <FolderRow label={label} path={path} extra={former} onOpen={onOpen} onChange={() => propose('choose_data_folder')}>
        {place && !place.is_usual && <Button variant="outline" onClick={() => propose('propose_usual_data_folder')}>Move back...</Button>}
      </FolderRow>
      {proposal && <DataFolderQuestion proposal={proposal} isOpen={isAsking} onClose={() => setIsAsking(false)} />}
    </>
  );
}

interface DataFolderQuestionProps {
  proposal: DataProposal;
  isOpen: boolean;
  onClose: () => void;
}

/** Says what will happen. Nothing happens before the restart. */
function DataFolderQuestion({ proposal, isOpen, onClose }: DataFolderQuestionProps) {
  const { folder, to, from, is_usual, size, is_clone, open_by, here, found } = proposal;
  const [isRestarting, setIsRestarting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => { if (isOpen) setError(null); }, [isOpen, proposal]);

  const confirm = useCallback(async () => {
    setIsRestarting(true);
    setError(null);
    try {
      // Meetily ends after this
      await invoke('change_data_folder', { folder: is_usual ? null : folder, usesFound: found !== null });
    } catch (error) {
      setError(String(error));
      setIsRestarting(false);
    }
  }, [folder, is_usual, found]);

  return (
    <Dialog open={isOpen} onOpenChange={(open) => { if (!open && !isRestarting) onClose(); }}>
      <DialogContent className="max-w-md">
        <DialogHeader>
          <DialogTitle>{found ? 'Use the data that is there?' : is_usual ? 'Move the data back?' : 'Move the data to this folder?'}</DialogTitle>
          <DialogDescription><span className="selectable break-words">{to}</span></DialogDescription>
        </DialogHeader>
        <div className="space-y-2 text-sm text-ink-muted">
          {found ? (
            <>
              <p>This folder already has {inWords(found)}. Here you have {inWords(here)}.</p>
              <p>The two are not put together. Meetily restarts and uses the data in this folder. What you have here stays in a folder of its own, and you can go back to it.</p>
            </>
          ) : (
            <>
              <p>{size} with {inWords(here)}, the settings and the models move from <span className="selectable break-words">{from}</span>. The recordings stay in their own folder.</p>
              <p>Meetily restarts, copies everything and checks the copy. Only then it uses the new folder. {!is_clone && 'With much data this takes some minutes. '}The old folder stays with another name until you put it into the Trash.</p>
            </>
          )}
          {open_by && (
            <p className="text-ink"><span className="font-medium">Other users of this Mac can get at your meetings there.</span> {open_by === 'disk'
              ? 'This disk ignores who owns a file. If you share this Mac, cancel, select the disk in the Finder, choose File > Get Info, and turn off “Ignore ownership on this volume” first.'
              : 'The permissions of this folder, or of one around it, let them in. If you share this Mac, cancel, select the folder in the Finder, choose File > Get Info, and change “Sharing & Permissions” first.'}</p>
          )}
          {!is_usual && !is_clone && <p>If the folder is on a disk that you unplug, quit Meetily before that, and connect the disk before you open Meetily.</p>}
        </div>
        {error && <JobError>{error}</JobError>}
        <DialogFooter>
          <Button variant="secondary" disabled={isRestarting} onClick={onClose}>Cancel</Button>
          <Button disabled={isRestarting} onClick={confirm}>{isRestarting ? 'Restarting...' : found ? 'Use and restart' : 'Move and restart'}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
