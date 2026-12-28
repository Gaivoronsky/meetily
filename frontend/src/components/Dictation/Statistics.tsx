import React, { useCallback, useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Check, Copy, Keyboard, Loader2 } from 'lucide-react';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Textarea } from '@/components/ui/textarea';
import { meetingLength } from '@/lib/time';
import { ProgramIcon } from './ProgramIcon';
import { lastDays, matchedWords, streak, totals, typingSpeed, USUAL_TYPING, type DictationReport } from './report';

const TYPING_KEY = 'typingSpeed';
const SAMPLE = 'The train leaves at nine, so we should meet at the station a little earlier. Bring the tickets and something warm to drink.';
const storedTyping = () => Number(localStorage.getItem(TYPING_KEY)) || null;
/** Minutes do not matter after ten hours */
const savedTime = (minutes: number) => (minutes >= 600 ? `${number(Math.round(minutes / 60))} h` : meetingLength(minutes * 60));
const number = (value: number) => value.toLocaleString('en-US');

function Fact({ value, label }: { value: string; label: string }) {
  return <div className="min-w-0 px-4 py-3"><div title={value} className="truncate text-xl font-semibold tabular-nums">{value}</div><div className="text-xs text-ink-muted">{label}</div></div>;
}

const WORDS = SAMPLE.split(' ');

/** Types a text to measure the speed, for the time that dictation saves */
function TypingTest({ onDone }: { onDone: (speed: number) => void }) {
  const [typed, setTyped] = useState('');
  const [hasFailed, setHasFailed] = useState(false);
  const started = useRef<number | null>(null);
  const finish = (text: string) => {
    const speed = typingSpeed(SAMPLE, text, (performance.now() - (started.current ?? performance.now())) / 1000);
    if (speed !== null) return onDone(speed);
    setHasFailed(true);
    setTyped('');
    started.current = null;
  };
  const type = (text: string) => {
    if (started.current === null) started.current = performance.now();
    setHasFailed(false);
    setTyped(text);
    if (text.trimEnd().endsWith(WORDS[WORDS.length - 1])) finish(text);
  };
  const found = matchedWords(SAMPLE, typed);
  const last = Math.max(-1, ...Array.from(found));
  return (
    <div className="space-y-2 rounded-card border border-line bg-card p-4">
      <p aria-hidden="true">
        {WORDS.map((word, index) => (
          <React.Fragment key={index}>
            <span className={found.has(index) ? 'text-ok-ink' : index < last ? 'bg-danger-soft text-danger-ink' : 'text-ink-muted'}>{word}</span>{' '}
          </React.Fragment>
        ))}
      </p>
      <Textarea
        autoFocus rows={3} value={typed} spellCheck={false} aria-label={`Type this: ${SAMPLE}`} placeholder="Type the text above. The time starts with the first letter."
        onChange={(event) => type(event.target.value)} onPaste={(event) => event.preventDefault()}
        onKeyDown={(event) => { if (event.key === 'Enter') { event.preventDefault(); if (typed) finish(typed); } }}
      />
      <p role="status" className="text-xs text-ink-muted">{hasFailed ? 'Too many words were different. Try it again.' : 'It ends with the last word, or with Return.'}</p>
    </div>
  );
}

/** A picture for sharing: only numbers, no texts */
async function shareCard(facts: Array<[string, string]>, bars: number[]) {
  const canvas = document.createElement('canvas');
  [canvas.width, canvas.height] = [1200, 630];
  const draw = canvas.getContext('2d')!;
  const font = (size: number, weight = 400) => { draw.font = `${weight} ${size}px -apple-system, system-ui, sans-serif`; };
  draw.fillStyle = '#1b1a18';
  draw.fillRect(0, 0, 1200, 630);
  draw.fillStyle = 'rgba(255, 255, 255, 0.92)';
  font(40, 600);
  draw.fillText('My dictations', 72, 108);
  facts.forEach(([value, label], index) => {
    const [x, y] = [72 + (index % 4) * 270, 210];
    draw.fillStyle = 'rgba(255, 255, 255, 0.95)';
    font(56, 600);
    // Not into the next column
    draw.fillText(value, x, y, 250);
    draw.fillStyle = 'rgba(255, 255, 255, 0.6)';
    font(24);
    draw.fillText(label, x, y + 38, 250);
  });
  const most = Math.max(1, ...bars);
  const step = 1056 / bars.length;
  bars.forEach((words, index) => {
    const height = Math.max(6, (words / most) * 220);
    draw.fillStyle = words > 0 ? '#0a84ff' : 'rgba(255, 255, 255, 0.14)';
    draw.beginPath();
    draw.roundRect(72 + index * step, 550 - height, step - 8, height, 6);
    draw.fill();
  });
  draw.fillStyle = 'rgba(255, 255, 255, 0.6)';
  font(24);
  draw.fillText('Meetily, last 30 days', 72, 596);
  const picture = new Promise<Blob>((done, fail) => canvas.toBlob((blob) => (blob ? done(blob) : fail(new Error('No picture'))), 'image/png'));
  // WebKit wants the promise itself, or the click does not count any more
  await navigator.clipboard.write([new ClipboardItem({ 'image/png': picture })]);
}

/** How much was dictated, when and where, and how much time that has saved */
export function Statistics({ isOpen, onClose }: { isOpen: boolean; onClose: () => void }) {
  const [report, setReport] = useState<DictationReport | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [typing, setTyping] = useState<number | null>(null);
  const [isTesting, setIsTesting] = useState(false);
  const [isCopied, setIsCopied] = useState(false);
  const load = useCallback(() => {
    setError(null);
    invoke<DictationReport>('get_dictation_report').then(setReport).catch((reason) => setError(String(reason)));
  }, []);
  useEffect(() => {
    if (!isOpen) return;
    setTyping(storedTyping());
    setIsTesting(false);
    load();
  }, [isOpen, load]);
  const setSpeed = (speed: number | null) => {
    if (speed) localStorage.setItem(TYPING_KEY, String(speed)); else localStorage.removeItem(TYPING_KEY);
    setTyping(speed);
    setIsTesting(false);
  };

  const sum = report && totals(report, typing ?? USUAL_TYPING);
  const days = report ? lastDays(report, 30) : [];
  const most = Math.max(1, ...days.map(({ words }) => words));
  const inRow = report ? streak(report) : 0;
  const rowLabel = inRow === 1 ? 'day in a row' : 'days in a row';
  const saved = savedTime(sum?.savedMinutes ?? 0);
  const share = async () => {
    if (!sum) return;
    try {
      const facts: Array<[string, string]> = [
        [number(sum.words), 'words'], [String(sum.speed), 'words per minute'], [saved, 'saved'], [String(inRow), rowLabel],
      ];
      await shareCard(facts, days.map(({ words }) => words));
      setIsCopied(true);
      setTimeout(() => setIsCopied(false), 1500);
    } catch (reason) {
      toast.error('Could not copy the picture', { description: String(reason) });
    }
  };

  return (
    <Dialog open={isOpen} onOpenChange={(open) => { if (!open) onClose(); }}>
      <DialogContent className="max-w-[640px]">
        <DialogHeader>
          <DialogTitle>Dictated</DialogTitle>
          <DialogDescription>Dictations that are still in the history. Meetings and transcribed files do not count.</DialogDescription>
        </DialogHeader>
        {error !== null && (
          <div role="alert" className="flex items-center gap-3">
            <p className="selectable min-w-0 flex-1 break-words text-ctl text-warn-ink">The dictations could not be counted. {error}</p>
            <Button variant="secondary" onClick={load}>Try again</Button>
          </div>
        )}
        {!report && error === null && <p role="status" className="flex items-center gap-2 text-ink-muted"><Loader2 className="size-3.5 animate-spin" /> Counting...</p>}
        {report && sum && (
          <>
            <div className="grid grid-cols-4 divide-x divide-line rounded-card border border-line bg-card">
              <Fact value={number(sum.words)} label="words" />
              <Fact value={String(sum.speed)} label="words per minute" />
              <Fact value={saved} label="saved" />
              <Fact value={String(inRow)} label={rowLabel} />
            </div>
            <figure className="rounded-card border border-line bg-card px-4 pb-3 pt-4">
              <div className="flex h-24 items-end gap-1" role="img" aria-label={`Words in each of the last 30 days, at most ${most}`}>
                {days.map(({ day, words }) => (
                  <span
                    key={day} title={`${new Date(`${day}T12:00`).toLocaleDateString(undefined, { day: 'numeric', month: 'long' })}: ${number(words)} words`}
                    className={`min-w-0 flex-1 rounded-sm ${words > 0 ? 'bg-brand-bright' : 'bg-raised'}`} style={{ height: words > 0 ? `${Math.max(6, (words / most) * 100)}%` : 3 }}
                  />
                ))}
              </div>
              <figcaption className="mt-2 text-xs text-ink-muted">Words on each of the last 30 days. {number(sum.count)} {sum.count === 1 ? 'dictation' : 'dictations'} in all.</figcaption>
            </figure>
            {report.places.length > 0 && (
              <ul className="space-y-1.5 rounded-card border border-line bg-card px-4 py-3">
                {report.places.map(({ app_id, app_name, words }) => (
                  <li key={app_name} className="flex items-center gap-2">
                    <ProgramIcon id={app_id} /><span className="w-36 truncate">{app_name}</span>
                    <span aria-hidden="true" className="h-1.5 flex-1 overflow-hidden rounded-full bg-raised"><span className="block h-full rounded-full bg-ink-muted" style={{ width: `${(words / report.places[0].words) * 100}%` }} /></span>
                    <span className="w-16 text-right text-ctl tabular-nums text-ink-muted">{number(words)}</span>
                  </li>
                ))}
              </ul>
            )}
            {isTesting && <TypingTest onDone={setSpeed} />}
            <div className="flex items-center gap-2">
              <p className="flex-1 text-xs text-ink-muted">
                {typing ? `Compared with your typing: ${typing} words per minute.` : `Compared with typing ${USUAL_TYPING} words per minute, as most people do.`}
              </p>
              {typing !== null && <Button variant="ghost" onClick={() => setSpeed(null)}>Use {USUAL_TYPING} again</Button>}
              <Button variant="secondary" onClick={() => setIsTesting(!isTesting)}><Keyboard /> {isTesting ? 'Stop' : 'Measure my typing'}</Button>
              <Button variant="secondary" disabled={sum.words === 0} onClick={share}>{isCopied ? <Check /> : <Copy />} Copy as picture</Button>
            </div>
          </>
        )}
      </DialogContent>
    </Dialog>
  );
}
