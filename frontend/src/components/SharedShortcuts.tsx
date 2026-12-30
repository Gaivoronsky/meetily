import React, { useContext, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { DictationContext } from '@/contexts/DictationContext';
import { RecordingWindowContext } from '@/contexts/RecordingWindowContext';
import { useSettings } from '@/contexts/SettingsContext';
import { useShortcutUses } from '@/hooks/useShortcutOwner';
import { shortcutName } from '@/lib/shortcut';
import { sharedShortcuts, type ShortcutUse, storedChanges, withoutSharing } from '@/lib/shortcutUses';

const REFUSED = 'refused-shortcuts';

/**
 * Two things with the same keys: only one of them works, and nobody would know why the other one does not. The fields in the
 * settings do not allow it, but an older version, new usual keys or a file that was changed by hand can bring it. Asked at
 * the start and as soon as it happens. Until there is an answer everything stays as it is.
 */
export function SharedShortcuts() {
  const uses = useShortcutUses();
  const recording = useContext(RecordingWindowContext);
  const dictation = useContext(DictationContext);
  /** Not now, but at the next start again */
  const [closed, setClosed] = useState<string[]>([]);
  // There are shortcuts only on macOS. Without all of them one could get keys that another one has.
  const isKnown = !!recording?.settings?.supported && !!dictation?.overview?.supported;
  const idOf = (sharing: ShortcutUse[]) => sharing.map(({ id, keys }) => `${id} ${keys}`).join();
  const sharing = isKnown ? sharedShortcuts(uses).find((all) => !closed.includes(idOf(all))) : undefined;
  useRefusedShortcuts(isKnown ? uses : []);
  if (!sharing) return null;

  const keys = shortcutName(sharing[0].keys!);
  /** What becomes of the others */
  const outcome = (kept: ShortcutUse) => withoutSharing(uses, sharing, kept)
    .map(({ use, keys: next }) => `${use.title}: ${next ? shortcutName(next) : 'no keys'}`).join('. ');
  const keep = (kept: ShortcutUse) => {
    const changes = storedChanges(withoutSharing(uses, sharing, kept));
    if (changes.recording) void recording!.change(changes.recording);
    if (changes.settings) dictation!.changeSettings(changes.settings);
    if (changes.modes) void dictation!.changeModes(changes.modes);
  };

  return (
    <Dialog open onOpenChange={(open) => { if (!open) setClosed((all) => [...all, idOf(sharing)]); }}>
      <DialogContent className="max-w-md" onInteractOutside={(event) => event.preventDefault()}>
        <DialogHeader>
          <DialogTitle>Which one keeps {keys}?</DialogTitle>
          <DialogDescription>
            They are set for {sharing.length === 2 ? 'two things' : `${sharing.length} things`} in Tandem, and only one can work.
          </DialogDescription>
        </DialogHeader>
        <div className="space-y-2">
          {sharing.map((use) => (
            <button
              key={use.id}
              type="button"
              onClick={() => keep(use)}
              className="block w-full rounded-lg border border-line bg-card px-3 py-2 text-left hover:bg-raised focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
            >
              <span className="block text-sm">{use.title}</span>
              <span className="block text-xs text-ink-muted">Then {outcome(use)}</span>
            </button>
          ))}
        </div>
        <p className="text-sm text-ink-muted">You can choose other keys in Settings &gt; Shortcuts.</p>
        <DialogFooter>
          <Button variant="secondary" onClick={() => setClosed((all) => [...all, idOf(sharing)])}>Not now</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

/** Tells which keys macOS does not give to Tandem at all, if macOS tells it. */
function useRefusedShortcuts(uses: ShortcutUse[]) {
  const { openSettings } = useSettings();
  const wanted = JSON.stringify([...new Set(uses.flatMap(({ keys }) => keys ?? []))]);
  useEffect(() => {
    let isOld = false;
    const ask = async () => {
      const shortcuts: string[] = JSON.parse(wanted);
      try {
        const refused = shortcuts.length > 0 ? await invoke<Array<{ keys: string; by_mac: boolean }>>('refused_shortcuts', { shortcuts }) : [];
        if (isOld) return;
        if (refused.length === 0) {
          toast.dismiss(REFUSED);
          return;
        }
        toast.warning('Some keys do not come to Tandem', {
          id: REFUSED,
          description: (
            <div className="space-y-1">
              {refused.map(({ keys, by_mac }) => (
                <p key={keys}>
                  {shortcutName(keys)} for {uses.find((use) => use.keys === keys)?.name}: {by_mac ? 'macOS uses these keys itself.' : 'macOS does not give them to Tandem.'}
                </p>
              ))}
              <p>Choose other keys in Settings &gt; Shortcuts.</p>
            </div>
          ),
          action: { label: 'Shortcuts', onClick: () => openSettings('shortcuts') },
          // The window can be hidden now
          duration: Infinity,
        });
      } catch (error) {
        console.error('Failed to ask for keys that do not work:', error);
      }
    };
    void ask();
    return () => { isOld = true; };
  }, [wanted, openSettings]);
}
