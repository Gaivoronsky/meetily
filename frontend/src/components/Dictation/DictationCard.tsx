import React, { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Check, ChevronDown, ChevronUp, Copy, Info, Loader2, RefreshCw, Trash2 } from 'lucide-react';
import { toast } from 'sonner';
import { SpeakerBar } from '@/components/MeetingDetails/SpeakerBar';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuLabel, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { useDictation } from '@/contexts/DictationContext';
import { dictationText, DictationSpeakersAPI, hasPictures, PENDING, segmentAt, segmentsOf, speakerKey, speakersIn, timeAgo, type Dictation } from '@/lib/dictation';
import { speakerColor, speakerName } from '@/lib/speakers';
import { formatDuration } from '@/lib/time';
import { cn, isMotionReduced } from '@/lib/utils';
import { Pictures } from './Pictures';
import { Player } from './Player';
import { useLanguageModelName } from './languageModel';
import { ModeIcon } from './PresetIcon';
import { ProgramIcon } from './ProgramIcon';

/** Opening and closing. The same as `duration-200` below */
const SLIDE_MS = 200;

const seconds = (ms: number) => (ms < 1000 ? `${ms} ms` : `${(ms / 1000).toFixed(1)} s`);

function Details({ dictation }: { dictation: Dictation }) {
  const { created_at, mode_name, duration_ms, voice_ms, language_ms, words, voice_model, language_model, prompt, imported, tuned } = dictation;
  const modelName = useLanguageModelName();
  const [isCopied, setIsCopied] = useState(false);
  const copyPrompt = async () => {
    try {
      await navigator.clipboard.writeText(prompt ?? '');
      setIsCopied(true);
      setTimeout(() => setIsCopied(false), 1500);
    } catch (reason) {
      toast.error('Could not copy the request', { description: String(reason) });
    }
  };
  const spent = voice_ms + (language_ms ?? 0);
  const facts = [
    ['Recorded', new Date(created_at).toLocaleString()],
    ['Mode', tuned ? `${mode_name}, tuned for this place` : mode_name],
    ['Words', String(words)],
    // Nothing of the rest is known of a text from another program
    ...(imported ? [] : [
      ['Transcription', [voice_model, seconds(voice_ms)].filter(Boolean).join(', ')],
      ...(language_ms === null ? [] : [['Language model', [language_model && modelName(language_model), seconds(language_ms)].filter(Boolean).join(', ')]]),
      ['Finished in', `${seconds(spent)} for ${seconds(duration_ms)} of sound`],
    ]),
  ];
  return (
    <div className="mt-2.5 space-y-2 border-t pt-3 text-ctl">
      <dl className="grid grid-cols-[110px_1fr] gap-y-1">
        {facts.map(([name, value]) => <React.Fragment key={name}><dt className="text-ink-muted">{name}</dt><dd>{value}</dd></React.Fragment>)}
      </dl>
      {language_ms !== null && spent > 0 && (
        // How the time was spent
        <div aria-hidden="true" className="flex h-1.5 gap-0.5 overflow-hidden rounded-full">
          <span className="bg-brand-bright" style={{ flexGrow: voice_ms }} />
          <span className="bg-ink-faint" style={{ flexGrow: language_ms }} />
        </div>
      )}
      {prompt && (
        <details className="pt-1">
          <summary className="w-fit rounded-sm text-ink-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">What the language model was asked</summary>
          <div className="relative mt-2 rounded-md border border-line bg-control">
            <pre className="selectable max-h-60 overflow-y-auto whitespace-pre-wrap break-words py-2 pl-3 pr-10 font-sans">{prompt}</pre>
            <Button variant="ghost" size="icon" title="Copy the request" onClick={copyPrompt} className="absolute right-2 top-1">{isCopied ? <Check className="text-ok-ink" /> : <Copy />}</Button>
          </div>
        </details>
      )}
    </div>
  );
}

/** Grows from no height, so that what is below slides */
function Slide({ isOpen, children }: { isOpen: boolean; children: React.ReactNode }) {
  return (
    <div className={cn('grid transition-[grid-template-rows,opacity] duration-200 ease-out motion-reduce:transition-none', isOpen ? 'grid-rows-[1fr] opacity-100' : 'grid-rows-[0fr] opacity-0')}>
      <div className="min-h-0 overflow-hidden">{children}</div>
    </div>
  );
}

interface DictationCardProps {
  dictation: Dictation;
  isOpen: boolean;
  onToggle: () => void;
  onDelete: () => void;
  onChanged: (dictation: Dictation) => void;
  /** How much of a long sound is written down, in percent */
  progress?: number;
  /** Null while no dictations are being selected */
  isSelected: boolean | null;
  onSelect: () => void;
}

/** A dictation in the history. A click opens it: its sound comes below the text, and buttons beside the program and the time. */
export function DictationCard({ dictation, isOpen, onToggle, onDelete, onChanged, progress, isSelected, onSelect }: DictationCardProps) {
  const { overview } = useDictation();
  const [view, setView] = useState<'result' | 'raw' | 'segments'>('result');
  const [from, setFrom] = useState<{ second: number } | null>(null);
  /** The sentence that is playing */
  const [current, setCurrent] = useState(-1);
  const list = useRef<HTMLOListElement>(null);
  // Written again, it has other sentences
  useEffect(() => setCurrent(-1), [dictation.segments]);
  useEffect(() => {
    const row = list.current?.children[current] as HTMLElement | undefined;
    if (!list.current || !row) return;
    // Only the list moves. scrollIntoView would also move the page.
    const { scrollTop, clientHeight } = list.current;
    if (row.offsetTop < scrollTop) list.current.scrollTop = row.offsetTop;
    else if (row.offsetTop + row.offsetHeight > scrollTop + clientHeight) list.current.scrollTop = row.offsetTop + row.offsetHeight - clientHeight;
  }, [current, view]);
  const [hasDetails, setHasDetails] = useState(false);
  const [isCopied, setIsCopied] = useState(false);
  const [isBusy, setIsBusy] = useState(false);
  // Each state has its own button. The focus goes from one to the other, or the keyboard would lose it.
  const button = useRef<HTMLButtonElement>(null);
  const wasOpen = useRef(isOpen);
  /** What an open card shows stays until the card is closed, or there would be nothing left to slide */
  const [isFilled, setIsFilled] = useState(isOpen);
  const isShown = isOpen || isFilled;
  const words = useRef<HTMLElement | null>(null);
  // Closed, the text has two lines at most. Its height has to move too, or the cards below would jump.
  const lastHeight = wasOpen.current === isOpen ? undefined : words.current?.offsetHeight;
  useLayoutEffect(() => {
    if (!lastHeight || !words.current || isMotionReduced()) return;
    words.current.animate({ height: [`${lastHeight}px`, `${words.current.offsetHeight}px`] }, { duration: SLIDE_MS, easing: 'ease-out' });
  }, [isOpen, lastHeight]);
  useEffect(() => {
    const isChanged = wasOpen.current !== isOpen;
    wasOpen.current = isOpen;
    if (isChanged && (document.activeElement === document.body || !document.activeElement)) button.current?.focus({ preventScroll: true });
    if (isOpen) return setIsFilled(true);
    if (!isChanged) return;
    const timer = setTimeout(() => {
      setIsFilled(false);
      // Otherwise the next opening would play it again
      setFrom(null);
      setCurrent(-1);
    }, SLIDE_MS);
    return () => clearTimeout(timer);
  }, [isOpen]);
  const { id, result, raw_text, error, app_id, app_name, created_at, mode_name, duration_ms, imported } = dictation;
  const text = isOpen && view === 'raw' ? raw_text : dictationText(dictation);

  const isPending = error === PENDING;
  const segments = isShown ? segmentsOf(dictation) : [];
  const speakers = speakersIn(segments);
  const shownText = text || (isPending ? `Writing...${progress === undefined ? '' : ` ${progress}%`}` : error ? 'Not transcribed' : 'No voice found');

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
      toast.error('Could not process the dictation again', { description: String(reason), duration: 10_000 });
    } finally {
      setIsBusy(false);
    }
  };

  const changeSpeakers = async (changed: Promise<Dictation>) => {
    try {
      onChanged(await changed);
      return true;
    } catch (reason) {
      toast.error('Could not change the speakers', { description: String(reason) });
      return false;
    }
  };

  if (isSelected !== null) {
    return (
      <li className={cn('relative mx-1.5 flex items-start gap-3 rounded-card border bg-card px-4 py-2.5 hover:bg-raised', isSelected ? 'border-brand-bright' : 'border-line')}>
        <input
          type="checkbox" checked={isSelected} onChange={onSelect} aria-label={shownText}
          className="mt-0.5 size-4 shrink-0 accent-brand-bright after:absolute after:inset-0 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
        />
        <span className="min-w-0">
          <span className={cn('line-clamp-2 [overflow-wrap:anywhere]', !text && 'italic text-ink-muted')}>{shownText}</span>
          <span className="mt-1 block text-ctl text-ink-muted">{[app_name, timeAgo(new Date(created_at))].filter(Boolean).join(' · ')}</span>
        </span>
      </li>
    );
  }
  const views = [
    { id: 'result', name: result !== null ? mode_name : 'Text' },
    ...(result !== null ? [{ id: 'raw', name: 'As spoken' }] : []),
    ...(segments.length > 1 ? [{ id: 'segments', name: segments.some(({ speaker }) => speaker) ? 'Speakers' : 'Segments' }] : []),
  ] as Array<{ id: typeof view; name: string }>;
  const copyButton = (className?: string) => (
    <Button variant="ghost" size="icon" title="Copy" onClick={copy} className={className}>{isCopied ? <Check className="text-ok-ink" /> : <Copy />}</Button>
  );
  return (
    // An open card is wider. The text stays where it is, or its lines would break anew.
    <li
      className={cn(
        'group relative rounded-card border py-2.5 transition-[margin,padding] duration-200 ease-out',
        isOpen ? 'border-line-strong bg-raised px-[22px]' : 'mx-1.5 border-line bg-card px-4 hover:bg-raised',
      )}
    >
      {isOpen ? (
        // Not a button, so that the text can be selected
        <p ref={(element) => { words.current = element; }} className={cn('overflow-hidden pr-8 [overflow-wrap:anywhere]', text ? 'selectable whitespace-pre-wrap' : 'italic text-ink-muted')}>{shownText}</p>
      ) : (
        <button
          ref={button} type="button" aria-expanded={false} onClick={onToggle}
          className="block w-full pr-8 text-left after:absolute after:inset-0 after:rounded-card focus-visible:outline-none focus-visible:after:ring-2 focus-visible:after:ring-ring"
        >
          <span ref={(element) => { words.current = element; }} className={cn('line-clamp-2 [overflow-wrap:anywhere]', !text && 'italic text-ink-muted')}>{shownText}</span>
        </button>
      )}
      {isOpen && (
        <Button ref={button} variant="ghost" size="icon" title="Close" aria-expanded onClick={onToggle} className="absolute right-2 top-2"><ChevronUp /></Button>
      )}
      {!isOpen && text && copyButton(cn('absolute right-2 top-2', !isCopied && 'opacity-0 focus-visible:opacity-100 group-hover:opacity-100'))}
      <Slide isOpen={isOpen}>
        {isShown && (
          <div className="pb-2 pt-2.5">
            {error && !isPending && <p className="selectable mb-2 text-ctl text-warn-ink">{result === null && raw_text ? `Written as spoken: ${error}` : error}</p>}
            {hasPictures(dictation) && <Pictures id={id} />}
            {imported ? <p className="text-ctl text-ink-muted">Imported as text. There is no sound.</p> : (
              <Player
                id={id} seconds={duration_ms / 1000} from={from} isOpen={isOpen}
                onPosition={(second) => setCurrent(second === null ? -1 : segmentAt(segments, second))}
              />
            )}
            {view === 'segments' && !isPending && (
              <SpeakerBar
                speakers={speakers} className="mt-2 px-0"
                // Without people there is a name or none
                onName={(key, who) => changeSpeakers(DictationSpeakersAPI.rename(id, key, who.kind === 'name' ? who.name : ''))}
                onMerge={(from, into) => changeSpeakers(DictationSpeakersAPI.merge(id, from, into))}
              />
            )}
            {view === 'segments' && (
              <ol ref={list} className="relative mt-2 max-h-72 overflow-y-auto">
                {segments.map(({ start, text: said, speaker }, index) => (
                  <li key={index}>
                    <button
                      type="button" title="Play from here" onClick={() => setFrom({ second: start })} aria-current={index === current || undefined}
                      className={cn('flex w-full gap-3 rounded-sm px-1 py-1 text-left hover:bg-hover focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring', index === current && 'bg-raised')}
                    >
                      <span className="shrink-0 text-ctl tabular-nums leading-[1.45rem] text-ink-muted">{formatDuration(start)}</span>
                      {speaker && <span className="max-w-[40%] shrink-0 truncate font-medium" style={{ color: speakerColor(speakerKey(speaker)) }}>{speakerName(speakerKey(speaker), speakers)}</span>}
                      <span className="[overflow-wrap:anywhere]">{said}</span>
                    </button>
                  </li>
                ))}
              </ol>
            )}
          </div>
        )}
      </Slide>
      <div className="mt-1 flex h-4 items-center gap-1.5 text-ctl text-ink-muted">
        {app_name && <><ProgramIcon id={app_id} /><span className="truncate">{app_name}</span><span aria-hidden="true">·</span></>}
        <time dateTime={created_at} title={new Date(created_at).toLocaleString()} className="shrink-0">{timeAgo(new Date(created_at))}</time>
        {isOpen && views.length > 1 && (
          <>
            <span aria-hidden="true">·</span>
            <DropdownMenu>
              <DropdownMenuTrigger title="Which text is shown" className="flex min-w-0 items-center gap-0.5 rounded-sm hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
                <span className="truncate">{views.find(({ id }) => id === view)?.name}</span><ChevronDown className="size-3.5 shrink-0" />
              </DropdownMenuTrigger>
              <DropdownMenuContent align="start">
                {views.map(({ id, name }) => (
                  <DropdownMenuItem key={id} onSelect={() => setView(id)}>
                    <span className="flex-1">{name}</span>{id === view && <Check className="text-brand-ink" />}
                  </DropdownMenuItem>
                ))}
              </DropdownMenuContent>
            </DropdownMenu>
          </>
        )}
        {isOpen && (
          // Higher than the line, which must not grow when they come
          <div className="-my-1.5 -mr-1.5 ml-auto flex shrink-0 gap-1 pl-2 duration-200 ease-out animate-in fade-in">
            <Button variant="ghost" size="icon" title="Delete" disabled={isBusy} onClick={onDelete}><Trash2 /></Button>
            <DropdownMenu>
              <DropdownMenuTrigger asChild>
                <Button variant="ghost" size="icon" disabled={isBusy || isPending || imported} title={imported ? 'Without its sound it cannot be processed again' : 'Process again'}>
                  {isBusy || isPending ? <Loader2 className="animate-spin" /> : <RefreshCw />}
                </Button>
              </DropdownMenuTrigger>
              <DropdownMenuContent align="end">
                <DropdownMenuLabel>Process again</DropdownMenuLabel>
                {overview?.modes.modes.map((mode) => (
                  <DropdownMenuItem key={mode.id} onSelect={() => again(mode.id)}>
                    <ModeIcon mode={mode} /> <span className="flex-1">{mode.name}</span>
                    {mode.name === mode_name && <Check className="text-brand-ink" />}
                  </DropdownMenuItem>
                ))}
              </DropdownMenuContent>
            </DropdownMenu>
            <Button variant="ghost" size="icon" title="Details" aria-pressed={hasDetails} onClick={() => setHasDetails(!hasDetails)}><Info /></Button>
            {text && copyButton()}
          </div>
        )}
      </div>
      <Slide isOpen={isOpen && hasDetails}>{isShown && hasDetails && <Details dictation={dictation} />}</Slide>
    </li>
  );
}
