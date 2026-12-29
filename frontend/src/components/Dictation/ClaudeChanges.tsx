import React, { useEffect, useRef } from 'react';
import { usePathname, useRouter } from 'next/navigation';
import { invoke } from '@tauri-apps/api/core';
import { ArrowRight } from 'lucide-react';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { SettingsGroup } from '@/components/ui/settings-group';
import { useDictation } from '@/contexts/DictationContext';
import type { ClaudeChange } from '@/lib/dictation';

const TOAST = 'claude-changes';
/** Lines of one message */
const MOST = 3;

const wordOf = ({ before, after }: ClaudeChange) => (after ?? before)?.word ?? '';

/** Tells what Claude has changed in the vocabulary, see src-tauri/src/dictation/by_claude.rs. The page itself shows it too. */
export function ClaudeChangesNotice() {
  const { overview } = useDictation();
  const router = useRouter();
  const isOnPage = usePathname() === '/vocabulary';
  /** The time of the last one that was told */
  const told = useRef('');
  const changes = overview?.claude_changes;
  const newest = changes?.[0]?.at ?? '';

  useEffect(() => {
    if (!changes) return;
    if (newest === '' || isOnPage) toast.dismiss(TOAST);
    else if (newest > told.current) {
      toast.info('Claude has changed the vocabulary', {
        id: TOAST,
        description: (
          <div className="space-y-1">
            {changes.slice(0, MOST).map((change) => (
              <p key={change.at} className="[overflow-wrap:anywhere]">
                {change.after?.replacement ? `“${wordOf(change)}” writes “${change.after.replacement}”` : `The replacement of “${wordOf(change)}” is removed`}
              </p>
            ))}
            {changes.length > MOST && <p>{changes.length - MOST} more</p>}
          </div>
        ),
        action: { label: 'Show', onClick: () => router.push('/vocabulary') },
        // The window can be hidden now
        duration: Infinity,
      });
    }
    if (newest > told.current) told.current = newest;
  }, [changes, newest, isOnPage, router]);
  return null;
}

/** All of it, until the user keeps or undoes it */
export function ClaudeChangesCard() {
  const { overview, reload } = useDictation();
  const changes = overview?.claude_changes ?? [];
  if (changes.length === 0) return null;
  const run = async (command: string, args: Record<string, string>, failure: string) => {
    try {
      await invoke(command, args);
    } catch (error) {
      toast.error(failure, { description: String(error) });
    }
    await reload();
  };
  return (
    <SettingsGroup
      title="Changed by Claude"
      action={<Button variant="secondary" onClick={() => run('keep_claude_changes', { until: changes[0].at }, 'Could not keep the changes')}>Keep all</Button>}
      footer="After a text with a replacement by Claude, Return is not pressed in terminals and AI chats, and your answers to coding agents come without it. It is yours once you save it below yourself."
    >
      {changes.map((change) => {
        const { before, after, at } = change;
        const word = wordOf(change);
        return (
          <div key={at} className="flex min-h-[46px] items-center gap-3 py-2">
            <div className="min-w-0 flex-1">
              <p className="flex items-center gap-2">
                <span className="selectable min-w-0 [overflow-wrap:anywhere]">{word}</span>
                {after?.replacement && <><ArrowRight aria-label="is replaced with" className="size-3.5 shrink-0 text-ink-muted" /><span className="selectable min-w-0 whitespace-pre-wrap [overflow-wrap:anywhere]">{after.replacement}</span></>}
              </p>
              <p className="whitespace-pre-wrap text-xs text-ink-muted [overflow-wrap:anywhere]">
                {!after?.replacement && 'Removed. '}{before === null ? 'New' : before.replacement === null ? 'Before, it was a word without a replacement' : `Before: ${before.replacement}`}
              </p>
            </div>
            <Button variant="outline" title={`Undo the change of ${word}`} onClick={() => run('undo_claude_change', { word }, 'Could not undo the change')}>Undo</Button>
          </div>
        );
      })}
    </SettingsGroup>
  );
}
