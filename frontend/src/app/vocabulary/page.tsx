'use client';

import React, { useRef, useState } from 'react';
import { ArrowRight, Pencil, Upload, X } from 'lucide-react';
import { toast } from 'sonner';
import { ClaudeChangesCard } from '@/components/Dictation/ClaudeChanges';
import { EmptyState } from '@/components/Meetings/EmptyState';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { PageHeader } from '@/components/ui/page-header';
import { SettingsLoading } from '@/components/ui/settings-group';
import { Textarea } from '@/components/ui/textarea';
import { useDictation } from '@/contexts/DictationContext';
import { addEntries, LARGEST_VOCABULARY, MOST_WORDS, readVocabulary, replaceEntry, type VocabularyEntry } from '@/lib/dictation';

export default function VocabularyPage() {
  const { overview, error, reload, changeVocabulary } = useDictation();
  const [word, setWord] = useState('');
  /** Null while only a word is being added */
  const [replacement, setReplacement] = useState<string | null>(null);
  /** The word of the entry that is being changed */
  const [changing, setChanging] = useState<string | null>(null);
  const wordField = useRef<HTMLInputElement>(null);
  const file = useRef<HTMLInputElement>(null);

  const entries = overview?.vocabulary ?? [];
  const typed = word.trim();
  const isKnown = entries.some((entry) => entry.word !== changing && entry.word.toLowerCase() === typed.toLowerCase());
  // A changed entry can lose its replacement
  const canAdd = overview !== null && typed !== '' && !isKnown && (changing !== null || replacement?.trim() !== '');
  // The field also searches
  const shown = typed && changing === null ? entries.filter((entry) => `${entry.word} ${entry.replacement ?? ''}`.toLowerCase().includes(typed.toLowerCase())) : entries;

  const show = (entry: VocabularyEntry | null) => {
    setWord(entry?.word ?? '');
    setReplacement(entry?.replacement ?? null);
    setChanging(entry?.word ?? null);
    wordField.current?.focus();
  };
  const save = () => {
    if (!canAdd) return;
    const next = { word: typed, replacement: replacement?.trim() || null };
    changeVocabulary((all) => (changing === null ? addEntries(all, [next]) : replaceEntry(all, changing, next)));
    show(null);
  };
  const onKeyDown = (event: React.KeyboardEvent) => {
    if (event.key === 'Escape' && changing !== null) show(null);
    else if (event.key === 'Escape' && replacement !== null) {
      setReplacement(null);
      wordField.current?.focus();
    }
    if (event.key !== 'Enter' || event.nativeEvent.isComposing) return;
    event.preventDefault();
    if (event.metaKey && replacement === null) {
      if (typed && !isKnown) setReplacement('');
    }
    else save();
  };
  const read = async (event: React.ChangeEvent<HTMLInputElement>) => {
    const chosen = event.target.files?.[0];
    event.target.value = '';
    if (!chosen) return;
    const refuse = () => toast.error('This file is too large', { description: `A vocabulary can have up to ${MOST_WORDS.toLocaleString('en-US')} words in a file of 3 MB.` });
    if (chosen.size > LARGEST_VOCABULARY) return refuse();
    const text = await chosen.text();
    if (text.includes('\uFFFD')) {
      toast.error('This file cannot be read', { description: 'Save it as UTF-8 and import it again.' });
      return;
    }
    const found = readVocabulary(text);
    if (found.length > MOST_WORDS) return refuse();
    const fresh = addEntries(entries, found).length - entries.length;
    changeVocabulary((all) => addEntries(all, found));
    if (found.length === 0) toast.info('No words found in this file');
    else toast.success(`${fresh} added`, { description: fresh < found.length ? `${found.length - fresh} were there already and stay as they are.` : undefined });
  };

  const row = ({ word: from, replacement: to, by_claude: isByClaude }: VocabularyEntry) => (
    <li key={from} className="group flex min-h-[40px] items-center gap-2 py-1.5">
      <span className="selectable min-w-0 [overflow-wrap:anywhere]">{from}</span>
      {to !== null && <><ArrowRight aria-label="is replaced with" className="size-3.5 shrink-0 text-ink-muted" /><span className="selectable min-w-0 whitespace-pre-wrap [overflow-wrap:anywhere]">{to}</span></>}
      <span className="flex-1" />
      {isByClaude && to !== null && <span className="shrink-0 text-xs text-ink-muted">by Claude</span>}
      <Button
        variant="ghost" size="icon" title={`Change ${from}`} onClick={() => show({ word: from, replacement: to })}
        className="shrink-0 opacity-0 focus-visible:opacity-100 group-hover:opacity-100"
      >
        <Pencil />
      </Button>
      <Button
        variant="ghost" size="icon" title={`Remove ${from}`}
        onClick={() => { if (changing === from) show(null); changeVocabulary((all) => all.filter((entry) => entry.word !== from)); }}
        className="shrink-0 opacity-0 focus-visible:opacity-100 group-hover:opacity-100"
      >
        <X />
      </Button>
    </li>
  );

  return (
    <div className="flex h-full flex-col">
      <PageHeader title="Vocabulary">
        <input ref={file} type="file" accept=".csv,.tsv,.txt,.json,text/csv,text/plain,application/json" className="hidden" onChange={read} />
        <Button variant="glass" size="icon" title="Import a CSV or JSON file: a word, or a word and its replacement, on each line" disabled={!overview} onClick={() => file.current?.click()}><Upload /></Button>
      </PageHeader>
      <div className="min-h-0 flex-1 overflow-y-scroll px-5 pb-6 pt-3">
        <div className="mx-auto max-w-[720px] space-y-4">
          {!overview && error ? (
            <EmptyState title="Could not load the vocabulary" description={<span className="selectable break-words">{error}</span>}>
              <Button variant="secondary" onClick={reload}>Try again</Button>
            </EmptyState>
          ) : (
            <>
              <div className="space-y-2">
                <div className="flex items-start gap-2">
                  <Input ref={wordField} autoFocus onKeyDown={onKeyDown} aria-label="Word" placeholder="Add or find a word" value={word} onChange={(event) => setWord(event.target.value)} className="flex-1" />
                  {replacement !== null && (
                    <>
                      <ArrowRight aria-hidden="true" className="mt-[7px] size-3.5 shrink-0 text-ink-muted" />
                      <Textarea
                        autoFocus aria-label="Replace with" placeholder="Replace with"
                        rows={Math.min(replacement.split('\n').length, 6)} value={replacement} onChange={(event) => setReplacement(event.target.value)}
                        // With Shift the key makes a new line
                        onKeyDown={(event) => { if (event.key !== 'Enter' || !event.shiftKey) onKeyDown(event); }}
                        className="min-h-7 flex-1 resize-none rounded-md px-2.5 py-[3px] animate-in fade-in slide-in-from-left-2 duration-150"
                      />
                    </>
                  )}
                </div>
                <div className="flex min-h-7 items-center gap-2">
                  <Button disabled={!canAdd} onClick={save}>{changing !== null ? 'Save' : replacement === null ? 'Add word' : 'Add replacement'} <kbd className="font-sans opacity-60">↩</kbd></Button>
                  {replacement === null && <Button variant="secondary" disabled={!typed || isKnown} onClick={() => setReplacement('')}>Replace with... <kbd className="font-sans opacity-60">⌘↩</kbd></Button>}
                  {changing !== null && <Button variant="ghost" onClick={() => show(null)}>Cancel</Button>}
                  {replacement !== null && !isKnown && <span className="text-xs text-ink-muted">⇧↩ makes a new line</span>}
                  {isKnown && <span role="status" className="text-ctl text-ink-muted">Already in the vocabulary</span>}
                </div>
              </div>
              <ClaudeChangesCard />
              {!overview ? <SettingsLoading>Loading the vocabulary...</SettingsLoading> : entries.length === 0 ? (
                <EmptyState
                  title="No words yet"
                  description="Add names and terms that should be spelled right. A replacement works in every mode: say “my address” and get the whole address."
                />
              ) : shown.length > 0 && <ul className="rounded-card border border-line bg-card px-4 [&>*+*]:border-t">{shown.map(row)}</ul>}
              {overview && (
                <p className="text-xs text-ink-muted">
                  Whisper gets the newest words before it listens, up to about 400 letters, and Deepgram, OpenAI and Groq up to 50 words. ElevenLabs gets
                  them only if a mode allows it, because it charges more for this. Parakeet, TinyASR and Cohere get none. After every model, a word of five letters
                  or more that differs from one of yours by a letter or two gets your spelling, also inside of a term with several words. So does a short
                  name that sounds the same. A word stays if macOS knows it, or has no dictionary for the language.
                </p>
              )}
            </>
          )}
        </div>
      </div>
    </div>
  );
}
