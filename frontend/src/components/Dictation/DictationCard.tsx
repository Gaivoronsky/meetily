import React, { useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Check, ChevronUp, Copy, Info, Loader2, RefreshCw, Trash2 } from 'lucide-react';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuLabel, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs';
import { useDictation } from '@/contexts/DictationContext';
import { dictationText, hasPictures, PENDING, timeAgo, type Dictation } from '@/lib/dictation';
import { cn } from '@/lib/utils';
import { Pictures } from './Pictures';
import { Player } from './Player';
import { PresetIcon } from './PresetIcon';
import { ProgramIcon } from './ProgramIcon';

const seconds = (ms: number) => (ms < 1000 ? `${ms} ms` : `${(ms / 1000).toFixed(1)} s`);

function Details({ dictation }: { dictation: Dictation }) {
  const { created_at, mode_name, duration_ms, voice_ms, language_ms, words } = dictation;
  const spent = voice_ms + (language_ms ?? 0);
  const facts = [
    ['Recorded', new Date(created_at).toLocaleString()],
    ['Mode', mode_name],
    ['Words', String(words)],
    ['Transcription', seconds(voice_ms)],
    ...(language_ms === null ? [] : [['Language model', seconds(language_ms)]]),
    ['Finished in', `${seconds(spent)} for ${seconds(duration_ms)} of sound`],
  ];
  return (
    <div className="mt-3 space-y-2 border-t pt-3 text-ctl">
      <dl className="grid grid-cols-[110px_1fr] gap-y-1">
        {facts.map(([name, value]) => <React.Fragment key={name}><dt className="text-ink-muted">{name}</dt><dd>{value}</dd></React.Fragment>)}
      </dl>
      {language_ms !== null && spent > 0 && (
        // How the time was spent
        <div aria-hidden="true" className="flex h-1.5 gap-0.5 overflow-hidden rounded-full">
          <span className="bg-brand-bright" style={{ flexGrow: voice_ms }} />
          <span className="bg-clay-500" style={{ flexGrow: language_ms }} />
        </div>
      )}
    </div>
  );
}

interface DictationCardProps {
  dictation: Dictation;
  isOpen: boolean;
  onToggle: () => void;
  onDelete: () => void;
  onChanged: (dictation: Dictation) => void;
}

/** A dictation in the history. A click opens it below its text: sound, unprocessed text, details. */
export function DictationCard({ dictation, isOpen, onToggle, onDelete, onChanged }: DictationCardProps) {
  const { overview } = useDictation();
  const [view, setView] = useState<'result' | 'raw'>('result');
  const [hasDetails, setHasDetails] = useState(false);
  const [isCopied, setIsCopied] = useState(false);
  const [isBusy, setIsBusy] = useState(false);
  // Each state has its own button. The focus goes from one to the other, or the keyboard would lose it.
  const button = useRef<HTMLButtonElement>(null);
  const wasOpen = useRef(isOpen);
  useEffect(() => {
    const isChanged = wasOpen.current !== isOpen;
    wasOpen.current = isOpen;
    if (isChanged && (document.activeElement === document.body || !document.activeElement)) button.current?.focus({ preventScroll: true });
  }, [isOpen]);
  const { id, result, raw_text, error, app_id, app_name, created_at, mode_name, duration_ms } = dictation;
  const text = isOpen && view === 'raw' ? raw_text : dictationText(dictation);

  const isPending = error === PENDING;
  const shownText = text || (isPending ? 'Writing...' : error ? 'Not transcribed' : 'No voice found');

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(text);
      setIsCopied(true);
      setTimeout(() => setIsCopied(false), 1500);
    } catch (reason) {
      toast.error('Could not copy the text', { description: String(reason) });
    }
  };
  const again = async (modeId: string) => {
    setIsBusy(true);
    try {
      onChanged(await invoke<Dictation>('process_dictation_again', { id, modeId }));
      setView('result');
    } catch (reason) {
      toast.error('Could not process the dictation again', { description: String(reason) });
    } finally {
      setIsBusy(false);
    }
  };

  return (
    <li className={cn('group relative rounded-card border border-line bg-card px-4 py-2.5', !isOpen && 'hover:bg-raised')}>
      {isOpen ? (
        // Not a button, so that the text can be selected
        <p className={cn('pr-16 [overflow-wrap:anywhere]', text ? 'selectable whitespace-pre-wrap' : 'italic text-ink-muted')}>{shownText}</p>
      ) : (
        <button
          ref={button} type="button" aria-expanded={false} onClick={onToggle}
          className="block w-full pr-16 text-left after:absolute after:inset-0 after:rounded-card focus-visible:outline-none focus-visible:after:ring-2 focus-visible:after:ring-ring"
        >
          <span className={cn('line-clamp-2 [overflow-wrap:anywhere]', !text && 'italic text-ink-muted')}>{shownText}</span>
        </button>
      )}
      {isOpen && (
        <Button ref={button} variant="ghost" size="icon" title="Close" aria-expanded onClick={onToggle} className="absolute right-2 top-2"><ChevronUp /></Button>
      )}
      <p className="mt-1 flex items-center gap-1.5 text-ctl text-ink-muted">
        {app_name && <><ProgramIcon id={app_id} /><span className="truncate">{app_name}</span><span aria-hidden="true">·</span></>}
        <time dateTime={created_at} title={new Date(created_at).toLocaleString()}>{timeAgo(new Date(created_at))}</time>
      </p>
      {text && (
        <Button
          variant="ghost" size="icon" title="Copy" onClick={copy}
          className={cn('absolute top-2', isOpen ? 'right-10' : 'right-2', !isOpen && !isCopied && 'opacity-0 focus-visible:opacity-100 group-hover:opacity-100')}
        >
          {isCopied ? <Check className="text-ok-ink" /> : <Copy />}
        </Button>
      )}
      {/* Grows from no height, so that the cards below slide */}
      <div className={cn('grid transition-[grid-template-rows,opacity] duration-200 ease-out motion-reduce:transition-none', isOpen ? 'grid-rows-[1fr] opacity-100' : 'grid-rows-[0fr] opacity-0')}>
        <div className="min-h-0 overflow-hidden">
          {isOpen && (
            <div className="pt-3">
              {error && !isPending && <p className="selectable mb-2 text-ctl text-warn-ink">{result === null && raw_text ? `Written as spoken: ${error}` : error}</p>}
              {hasPictures(dictation) && <Pictures id={id} />}
              <Player id={id} seconds={duration_ms / 1000} />
              <div className="mt-2 flex items-center gap-1">
                {result !== null && (
                  <Tabs value={view} onValueChange={(next) => setView(next as typeof view)}>
                    <TabsList aria-label="Text">
                      <TabsTrigger value="result">{mode_name}</TabsTrigger>
                      <TabsTrigger value="raw">As spoken</TabsTrigger>
                    </TabsList>
                  </Tabs>
                )}
                <span className="flex-1" />
                <DropdownMenu>
                  <DropdownMenuTrigger asChild>
                    <Button variant="ghost" size="icon" disabled={isBusy || isPending} title="Process again">
                      {isBusy || isPending ? <Loader2 className="animate-spin" /> : <RefreshCw />}
                    </Button>
                  </DropdownMenuTrigger>
                  <DropdownMenuContent align="end">
                    <DropdownMenuLabel>Process again</DropdownMenuLabel>
                    {overview?.modes.modes.map((mode) => (
                      <DropdownMenuItem key={mode.id} onSelect={() => again(mode.id)}>
                        <PresetIcon preset={mode.preset} /> <span className="flex-1">{mode.name}</span>
                        {mode.name === mode_name && <Check className="text-brand-ink" />}
                      </DropdownMenuItem>
                    ))}
                  </DropdownMenuContent>
                </DropdownMenu>
                <Button variant="ghost" size="icon" title="Details" aria-pressed={hasDetails} onClick={() => setHasDetails(!hasDetails)}><Info /></Button>
                <Button variant="ghost" size="icon" title="Delete" disabled={isBusy} onClick={onDelete}><Trash2 /></Button>
              </div>
              {hasDetails && <Details dictation={dictation} />}
            </div>
          )}
        </div>
      </div>
    </li>
  );
}
