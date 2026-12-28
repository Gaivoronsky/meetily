'use client';

import React, { useRef, useState } from 'react';
import { ArrowRight, Upload, X } from 'lucide-react';
import { toast } from 'sonner';
import { EmptyState } from '@/components/Meetings/EmptyState';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { PageHeader } from '@/components/ui/page-header';
import { SettingsLoading } from '@/components/ui/settings-group';
import { useDictation } from '@/contexts/DictationContext';
import { addEntries, readVocabularyCsv, type VocabularyEntry } from '@/lib/dictation';

export default function VocabularyPage() {
  const { overview, error, reload, changeVocabulary } = useDictation();
  const [word, setWord] = useState('');
  /** Null while only a word is being added */
  const [replacement, setReplacement] = useState<string | null>(null);
  const wordField = useRef<HTMLInputElement>(null);
  const file = useRef<HTMLInputElement>(null);

  const entries = overview?.vocabulary ?? [];
  const typed = word.trim();
  const isKnown = entries.some((entry) => entry.word.toLowerCase() === typed.toLowerCase());
  const canAdd = overview !== null && typed !== '' && !isKnown && replacement?.trim() !== '';
  // The field also searches
  const shown = typed ? entries.filter((entry) => `${entry.word} ${entry.replacement ?? ''}`.toLowerCase().includes(typed.toLowerCase())) : entries;

  const add = () => {
    if (!canAdd) return;
    changeVocabulary((all) => addEntries(all, [{ word: typed, replacement: replacement?.trim() ?? null }]));
    setWord('');
    setReplacement(null);
    wordField.current?.focus();
  };
  const onKeyDown = (event: React.KeyboardEvent) => {
    if (event.key === 'Escape' && replacement !== null) {
      setReplacement(null);
      wordField.current?.focus();
    }
    if (event.key !== 'Enter' || event.nativeEvent.isComposing) return;
    event.preventDefault();
    if (event.metaKey && replacement === null) {
      if (typed && !isKnown) setReplacement('');
    }
    else add();
  };
  const read = async (event: React.ChangeEvent<HTMLInputElement>) => {
    const chosen = event.target.files?.[0];
    event.target.value = '';
    if (!chosen) return;
    const text = await chosen.text();
    if (text.includes('\uFFFD')) {
      toast.error('This file cannot be read', { description: 'Save it as UTF-8 and import it again.' });
      return;
    }
    const found = readVocabularyCsv(text);
    const fresh = addEntries(entries, found).length - entries.length;
    changeVocabulary((all) => addEntries(all, found));
    if (found.length === 0) toast.info('No words found in this file');
    else toast.success(`${fresh} added`, { description: fresh < found.length ? `${found.length - fresh} were there already and stay as they are.` : undefined });
  };

  const row = ({ word: from, replacement: to }: VocabularyEntry) => (
    <li key={from} className="group flex min-h-[40px] items-center gap-2 py-1.5">
      <span className="selectable min-w-0 [overflow-wrap:anywhere]">{from}</span>
      {to !== null && <><ArrowRight aria-label="is replaced with" className="size-3.5 shrink-0 text-ink-muted" /><span className="selectable min-w-0 whitespace-pre-wrap [overflow-wrap:anywhere]">{to}</span></>}
      <span className="flex-1" />
      <Button
        variant="ghost" size="icon" title={`Remove ${from}`} onClick={() => changeVocabulary((all) => all.filter((entry) => entry.word !== from))}
        className="shrink-0 opacity-0 focus-visible:opacity-100 group-hover:opacity-100"
      >
        <X />
      </Button>
    </li>
  );

  return (
    <div className="flex h-full flex-col">
      <PageHeader title="Vocabulary">
        <input ref={file} type="file" accept=".csv,.txt,text/csv,text/plain" className="hidden" onChange={read} />
        <Button variant="glass" size="icon" title="Import a CSV file: a word, or a word and its replacement, on each line" disabled={!overview} onClick={() => file.current?.click()}><Upload /></Button>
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
                <div className="flex items-center gap-2">
                  <Input ref={wordField} autoFocus onKeyDown={onKeyDown} aria-label="Word" placeholder="Add or find a word" value={word} onChange={(event) => setWord(event.target.value)} className="flex-1" />
                  {replacement !== null && (
                    <>
                      <ArrowRight aria-hidden="true" className="size-3.5 shrink-0 text-ink-muted" />
                      <Input autoFocus onKeyDown={onKeyDown} aria-label="Replace with" placeholder="Replace with" value={replacement} onChange={(event) => setReplacement(event.target.value)} className="flex-1 animate-in fade-in slide-in-from-left-2 duration-150" />
                    </>
                  )}
                </div>
                <div className="flex min-h-7 items-center gap-2">
                  <Button disabled={!canAdd} onClick={add}>{replacement === null ? 'Add word' : 'Add replacement'} <kbd className="font-sans opacity-60">↩</kbd></Button>
                  {replacement === null && <Button variant="secondary" disabled={!typed || isKnown} onClick={() => setReplacement('')}>Replace with... <kbd className="font-sans opacity-60">⌘↩</kbd></Button>}
                  {isKnown && <span role="status" className="text-ctl text-ink-muted">Already in the vocabulary</span>}
                </div>
              </div>
              {!overview ? <SettingsLoading>Loading the vocabulary...</SettingsLoading> : entries.length === 0 ? (
                <EmptyState
                  title="No words yet"
                  description="Add names and terms, and modes with Claude will spell them right. A replacement works in every mode: say “my address” and get the whole address."
                />
              ) : shown.length > 0 && <ul className="rounded-card border border-line bg-card px-4 [&>*+*]:border-t">{shown.map(row)}</ul>}
            </>
          )}
        </div>
      </div>
    </div>
  );
}
