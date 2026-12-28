import { useCallback, useEffect, useRef, useState } from 'react';

interface Options {
  /** What is stored of a text, for example without spaces around it */
  clean?: (text: string) => string;
  delay?: number;
}

/**
 * Text that is saved shortly after the last letter, and also when its field or its page goes away.
 * `save` tells whether it worked: if not, the field keeps the text and tries again with the next change.
 */
export function useDraft(value: string, save: (text: string) => Promise<boolean> | void, { clean = (text) => text, delay = 600 }: Options = {}) {
  const [text, setText] = useState(value);
  const shown = useRef(value);
  const unsaved = useRef<string | null>(null);
  const saveRef = useRef(save);
  saveRef.current = save;
  const cleanRef = useRef(clean);
  cleanRef.current = clean;

  const flush = useCallback(() => {
    if (unsaved.current === null) return;
    const latest = unsaved.current;
    unsaved.current = null;
    void saveRef.current(cleanRef.current(latest))?.then((isSaved) => {
      if (!isSaved && unsaved.current === null) unsaved.current = latest;
    });
  }, []);

  useEffect(() => {
    // What was just saved comes back. The field may show it with a space that belongs to the next word.
    if (unsaved.current !== null || value === cleanRef.current(shown.current)) return;
    shown.current = value;
    setText(value);
  }, [value]);
  useEffect(() => {
    if (unsaved.current === null) return;
    const timer = setTimeout(flush, delay);
    return () => clearTimeout(timer);
  }, [text, delay, flush]);
  useEffect(() => flush, [flush]);

  const change = (next: string) => {
    unsaved.current = next;
    shown.current = next;
    setText(next);
  };
  /** The field was left: it shows what is stored */
  const leave = () => {
    flush();
    const stored = cleanRef.current(shown.current);
    shown.current = stored;
    setText(stored);
  };
  return { text, change, leave };
}
