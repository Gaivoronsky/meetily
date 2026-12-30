import React, { useEffect, useRef, useState } from 'react';
import { RotateCcw, X } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { SettingsRow } from '@/components/ui/settings-group';
import { heldModifiers, readShortcut, shortcutKeycaps, shortcutName } from '@/lib/shortcut';
import { cn } from '@/lib/utils';

function Keycaps({ keys }: { keys: string[] }) {
  return keys.map((key) => (
    <kbd
      key={key}
      className="flex h-[21px] min-w-[21px] items-center justify-center rounded-sm bg-keycap px-1.5 font-sans text-ctl font-medium text-ink shadow-keycap"
    >
      {key}
    </kbd>
  ));
}

interface ShortcutRowProps {
  id: string;
  label: string;
  description: React.ReactNode;
  /** As in lib/shortcut.ts, or null for no shortcut */
  value: string | null;
  /** Null if there is none at first */
  defaultValue: string | null;
  onChange: (value: string | null) => void;
  /** What else in Tandem already has these keys */
  ownerOf?: (shortcut: string) => string | null;
  /** While the field listens, the current shortcut must not do its work */
  onListening: (isListening: boolean) => void;
}

/** A settings row with a field that takes the next pressed keys as the shortcut. */
export function ShortcutRow({ id, label, description, value, defaultValue, onChange, ownerOf, onListening }: ShortcutRowProps) {
  const [isListening, setIsListening] = useState(false);
  const [held, setHeld] = useState<string[]>([]);
  const [problem, setProblem] = useState<string | null>(null);
  const field = useRef<HTMLButtonElement>(null);
  const onChangeRef = useRef(onChange);
  onChangeRef.current = onChange;
  const ownerOfRef = useRef(ownerOf);
  ownerOfRef.current = ownerOf;
  const onListeningRef = useRef(onListening);
  onListeningRef.current = onListening;

  useEffect(() => {
    if (!isListening) return;
    onListeningRef.current(true);
    // On the window, before the settings dialog, which closes on Escape
    const onKey = (event: KeyboardEvent) => {
      event.preventDefault();
      event.stopPropagation();
      setHeld(heldModifiers(event));
      if (event.type === 'keyup' || event.repeat) return;
      if (event.key === 'Escape') {
        setIsListening(false);
        return;
      }
      const pressed = readShortcut(event);
      const owner = pressed && 'shortcut' in pressed ? ownerOfRef.current?.(pressed.shortcut) : null;
      setProblem(pressed && 'problem' in pressed ? pressed.problem : owner ? `Already used by ${owner}.` : null);
      if (pressed && 'shortcut' in pressed && !owner) {
        setIsListening(false);
        onChangeRef.current(pressed.shortcut);
      }
    };
    // Another program comes to the front: WebKit does not tell the field
    const stop = () => setIsListening(false);
    window.addEventListener('blur', stop);
    window.addEventListener('keydown', onKey, true);
    window.addEventListener('keyup', onKey, true);
    return () => {
      window.removeEventListener('blur', stop);
      window.removeEventListener('keydown', onKey, true);
      window.removeEventListener('keyup', onKey, true);
      onListeningRef.current(false);
      setHeld([]);
      setProblem(null);
    };
  }, [isListening]);

  const listen = () => {
    // WebKit does not focus a clicked button, and without the focus nothing would stop the listening
    field.current?.focus();
    setIsListening(true);
  };

  /** The pressed button can disappear */
  const set = (next: string | null) => {
    field.current?.focus();
    onChange(next);
  };

  const keys = isListening ? held : value ? shortcutKeycaps(value) : [];
  const shared = value ? ownerOf?.(value) : null;
  return (
    <SettingsRow
      htmlFor={id}
      label={label}
      description={isListening
        ? <span role="status" className={problem ? 'text-warn-ink' : undefined}>{problem ?? 'Press the new keys. Esc stops.'}</span>
        : shared ? <span className="text-warn-ink">{`Already used by ${shared}. Choose other keys.`}</span> : description}
    >
      {!isListening && defaultValue && value !== defaultValue && !ownerOf?.(defaultValue) && (
        <Button
          variant="ghost" size="icon" onClick={() => set(defaultValue)}
          title={`Use ${shortcutName(defaultValue)} again`} aria-label={`Use ${shortcutName(defaultValue)} again`}
        >
          <RotateCcw />
        </Button>
      )}
      {!isListening && value && (
        <Button variant="ghost" size="icon" title="Remove the shortcut" aria-label="Remove the shortcut" onClick={() => set(null)}>
          <X />
        </Button>
      )}
      <button
        ref={field}
        id={id}
        type="button"
        aria-label={`${label}: ${isListening ? 'press the keys' : value ? shortcutName(value) : 'record a shortcut'}`}
        aria-describedby={`${id}-about`}
        onClick={listen}
        onBlur={() => setIsListening(false)}
        // A key that is still held after it was taken must not press the button
        onKeyDown={(event) => { if (event.repeat) event.preventDefault(); }}
        className={cn(
          'flex h-7 items-center gap-1 rounded-md border bg-control text-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring',
          keys.length > 0 ? 'px-[3px]' : 'px-2.5 text-ink-muted',
          isListening ? 'border-brand-bright ring-1 ring-brand-bright' : 'border-line hover:bg-raised',
        )}
      >
        {keys.length > 0 ? <Keycaps keys={keys} /> : isListening ? 'Press keys...' : 'Record shortcut'}
      </button>
    </SettingsRow>
  );
}
