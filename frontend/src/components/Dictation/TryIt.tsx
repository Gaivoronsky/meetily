import React, { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Textarea } from '@/components/ui/textarea';
import { useDictation } from '@/contexts/DictationContext';
import { dictationKeys, howToDictate } from '@/lib/dictation';
import { cn } from '@/lib/utils';

/** A place for the first dictation. Nothing that is written here is kept. */
export function TryIt({ className }: { className?: string }) {
  const { overview } = useDictation();
  const [hasWords, setHasWords] = useState(true);
  useEffect(() => {
    invoke<{ words: number }>('get_dictation_stats').then(({ words }) => setHasWords(words > 0)).catch(() => {});
  }, []);
  const keys = overview && dictationKeys(overview);
  // It goes when the page is opened again after the first dictation
  if (hasWords || !keys) return null;
  return (
    <div className={cn('space-y-2', className)}>
      <label htmlFor="try-dictation" className="block">Try it: click into the field, {howToDictate(keys)}</label>
      <Textarea id="try-dictation" rows={3} placeholder="Your words appear here" />
    </div>
  );
}
