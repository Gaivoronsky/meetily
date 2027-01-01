import React, { useRef } from 'react';
import { cn } from '@/lib/utils';

const CONTROL_KEYS = ['Shift', 'Control', 'Alt', 'Meta', 'Escape'];
/** A time is a button, and whoever uses it does not write */
const isInText = ({ target }: React.SyntheticEvent) => !(target as Element).closest('.line-time');

/**
 * Tab moves on through the page until somebody really edits the text inside. The editor takes every Tab to indent, which
 * would change the text of everyone who only passes by.
 */
export function PassTabs({ children, className, takesTab }: {
  children: React.ReactNode;
  className?: string;
  /** Something can be indented where the cursor is */
  takesTab?: () => boolean;
}) {
  const isEditing = useRef(false);
  return (
    <div
      className={cn('selectable', className)}
      onPointerDownCapture={(event) => { if (isInText(event)) isEditing.current = true; }}
      onBlurCapture={() => { isEditing.current = false; }}
      onKeyDownCapture={(event) => {
        if (event.key === 'Tab') {
          if (!isEditing.current || takesTab?.() === false) event.stopPropagation();
        } else if (isInText(event) && !CONTROL_KEYS.includes(event.key)) {
          isEditing.current = true;
        }
      }}
    >
      {children}
    </div>
  );
}
