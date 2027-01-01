import React, { useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { JobError, JobProgress } from '@/components/shared/JobState';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import type { Release, Updates } from '@/hooks/useUpdates';
import { openLink } from '@/lib/openLink';
import { ReleaseNotes } from './ReleaseNotes';

const RELEASES = 'https://github.com/Gaivoronsky/tandem/releases';
/** The button waits for the end of something, and comes back soon after it */
const LOOK_MS = 1000;
/** Something had begun when it got there, so Tandem has not opened it */
export const IN_PLACE = 'It is in its place already, and comes the next time that Tandem opens.';

interface Readiness {
  /** What has to end first, such as "Downloading a model" */
  waits_for: string | null;
  /** Why this app cannot be replaced where it is */
  problem: string | null;
}

interface Progress {
  done: number;
  all: number | null;
  /** It is downloaded, and nobody can stop it any more */
  is_replacing: boolean;
}

const inMB = (bytes: number) => `${Math.round(bytes / 1_000_000)} MB`;

function inWords(progress: Progress | null): string {
  if (!progress) return 'Asking GitHub...';
  if (progress.is_replacing) return 'Copying the database and putting the new version into its place...';
  return progress.all ? `Downloading ${inMB(progress.done)} of ${inMB(progress.all)}` : `Downloading, ${inMB(progress.done)}`;
}

const isVisible = () => document.visibilityState === 'visible';

const cancel = () => invoke('cancel_update').catch((error) => console.error('Failed to cancel the update:', error));

interface UpdateDialogProps {
  release: Release;
  isInPlace: boolean;
  isOpen: boolean;
  onClose: () => void;
}

/** What is new, what happens, and the one button that begins it */
function UpdateDialog({ release, isInPlace, isOpen, onClose }: UpdateDialogProps) {
  const [readiness, setReadiness] = useState<Readiness | null>(null);
  const [progress, setProgress] = useState<Progress | null>(null);
  const [state, setState] = useState<'idle' | 'running' | 'restarting'>('idle');
  const [error, setError] = useState<string | null>(null);
  const isOpenRef = useRef(isOpen);
  isOpenRef.current = isOpen;

  useEffect(() => {
    if (!isOpen || state !== 'idle') return;
    let isCurrent = true;
    const ask = async () => {
      try {
        const readiness = await invoke<Readiness>('get_update_readiness');
        if (isCurrent) setReadiness(readiness);
      } catch (error) {
        console.error('Failed to ask whether an update can begin:', error);
      }
    };
    // Not while nobody sees it: the window can be closed for days with this dialog in it
    let timer: ReturnType<typeof setInterval> | undefined;
    const look = () => {
      clearInterval(timer);
      if (!isVisible()) return;
      void ask();
      timer = setInterval(ask, LOOK_MS);
    };
    look();
    document.addEventListener('visibilitychange', look);
    return () => {
      isCurrent = false;
      clearInterval(timer);
      document.removeEventListener('visibilitychange', look);
    };
  }, [isOpen, state]);

  useEffect(() => {
    if (!isOpen) return;
    const listening = listen<Progress>('update-progress', ({ payload }) => setProgress(payload));
    return () => { void listening.then((stop) => stop()); };
  }, [isOpen]);

  // Nothing goes on without its dialog, for example if the page changes, and nothing stays in the memory for it
  useEffect(() => () => { if (isOpenRef.current) void cancel(); }, []);

  const update = async () => {
    setState('running');
    setProgress(null);
    setError(null);
    try {
      // Otherwise it was cancelled, or something has begun meanwhile and has to end first
      const isInstalled = await invoke<boolean>('install_update', { version: release.version });
      setState(isInstalled ? 'restarting' : 'idle');
    } catch (error) {
      setError(String(error));
      setState('idle');
    }
  };
  const close = () => {
    if (state === 'running') return;
    // What was downloaded is not needed any more
    void cancel();
    setError(null);
    onClose();
  };

  const obstacle = readiness?.problem ?? (readiness?.waits_for && `This has to end first: ${readiness.waits_for}.`);
  return (
    <Dialog open={isOpen} onOpenChange={(open) => { if (!open) close(); }}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Update to Tandem {release.version}</DialogTitle>
          <DialogDescription>
            {isInPlace ? `${IN_PLACE} With Update and restart it comes at once.` : 'Tandem downloads the new version from GitHub, puts it into the place of this one, and opens again.'}
            {' '}Your meetings and settings stay.
          </DialogDescription>
        </DialogHeader>
        {state === 'idle' ? (
          <>
            <ReleaseNotes className="rounded-lg border border-line bg-card px-3 py-2">{release.notes}</ReleaseNotes>
            <p className="text-sm">
              After that macOS takes Tandem for another app, and you have to allow everything again: the microphone, the system audio and Accessibility,
              the calendars and Reminders if Tandem uses them, the screen if you draw on it, and the API keys in the keychain.
            </p>
            {error && <JobError>{error}</JobError>}
            {obstacle && <p role="status" className="text-sm text-warn-ink">{obstacle}</p>}
            {(error || readiness?.problem) && (
              <p className="text-sm">
                {error && 'Tandem is as it was. '}You can also download the new version yourself:{' '}
                <button type="button" onClick={() => void openLink(`${RELEASES}/tag/v${release.version}`)} className="text-brand-ink hover:underline">open its page</button>.
              </p>
            )}
          </>
        ) : (
          <div role="status">
            <JobProgress
              progress={{
                progress_percentage: progress?.is_replacing ? 100 : progress?.all ? (progress.done / progress.all) * 100 : 0,
                message: state === 'restarting' ? 'Tandem opens again in a moment...' : inWords(progress),
              }}
            />
          </div>
        )}
        <DialogFooter>
          {state === 'idle' ? (
            <>
              <Button variant="secondary" onClick={close}>Later</Button>
              <Button onClick={() => void update()} disabled={!readiness || !!obstacle}>Update and restart</Button>
            </>
          ) : (
            <Button variant="secondary" onClick={() => void cancel()} disabled={state === 'restarting' || !!progress?.is_replacing}>Cancel</Button>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

/** The dialog with its button elsewhere. It stays open if the version is gone meanwhile: it says so, or Tandem is about to restart. */
export function useUpdateDialog(updates: Updates | null | undefined) {
  const found = updates?.found ?? null;
  const [last, setLast] = useState<Release | null>(null);
  const [isOpen, setIsOpen] = useState(false);
  const release = found ?? last;
  return {
    open: () => { setLast(found); setIsOpen(true); },
    dialog: release && <UpdateDialog release={release} isInPlace={!!updates?.is_in_place} isOpen={isOpen} onClose={() => setIsOpen(false)} />,
  };
}
