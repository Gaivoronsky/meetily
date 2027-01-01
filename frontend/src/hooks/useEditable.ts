import { useEffect, useRef, useState } from 'react';

/**
 * A text in a button that becomes a field when it is clicked. Enter and a click elsewhere save, Escape cancels, and an empty
 * text is not saved. `onSave` rejects if that did not work: the text stays in the field then.
 */
export function useEditable(text: string, onSave: (text: string) => void | Promise<void>) {
  /** Null while it is a button */
  const [draft, setDraft] = useState<string | null>(null);
  const isEditing = draft !== null;
  const buttonRef = useRef<HTMLButtonElement>(null);
  const fieldRef = useRef<HTMLInputElement & HTMLTextAreaElement>(null);
  const isKeyboard = useRef(false);

  // Enter and Escape remove the field that has the focus
  useEffect(() => {
    if (!isEditing && isKeyboard.current) buttonRef.current?.focus();
    isKeyboard.current = false;
  }, [isEditing]);

  // A press on a part that moves the window does not take the focus from the field
  useEffect(() => {
    if (!isEditing) return;
    const finish = (event: PointerEvent) => {
      if (event.target !== fieldRef.current) fieldRef.current?.blur();
    };
    document.addEventListener('pointerdown', finish);
    return () => document.removeEventListener('pointerdown', finish);
  }, [isEditing]);

  const isEmpty = !draft?.trim();
  const save = async () => {
    const next = draft?.trim();
    try {
      if (next && next !== text) await onSave(next);
      setDraft(null);
    } catch {
      // The caller has shown the reason
    }
  };
  const fieldProps = {
    ref: fieldRef,
    autoFocus: true,
    value: draft ?? '',
    'aria-invalid': isEmpty,
    onFocus: (event: React.FocusEvent<HTMLInputElement | HTMLTextAreaElement>) => event.target.select(),
    // A field with several lines gets a pasted text as it is
    onChange: (event: React.ChangeEvent<HTMLInputElement | HTMLTextAreaElement>) => setDraft(event.target.value.replace(/\s*\n\s*/g, ' ')),
    onBlur: save,
    onKeyDown: (event: React.KeyboardEvent<HTMLInputElement | HTMLTextAreaElement>) => {
      if (event.key === 'Escape') {
        isKeyboard.current = true;
        setDraft(null);
      }
      // Enter also confirms a word in some input methods
      if (event.key === 'Enter' && !isEmpty && !event.nativeEvent.isComposing) {
        isKeyboard.current = true;
        // Otherwise the same key press clicks the button that takes the place of the field
        event.preventDefault();
        event.currentTarget.blur();
      }
    },
  };
  return { draft, buttonProps: { ref: buttonRef, onClick: () => setDraft(text) }, fieldProps };
}
