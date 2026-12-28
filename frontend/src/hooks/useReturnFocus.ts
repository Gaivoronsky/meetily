import { useRef } from 'react';

/** The element to return to. An item of a menu disappears with the menu, its button stays. */
function focused(): HTMLElement | null {
  const active = document.activeElement as HTMLElement | null;
  const menu = active?.closest('[role="menu"]');
  return menu ? document.getElementById(menu.getAttribute('aria-labelledby') ?? '') : active;
}

/** The last one on the page itself, for a dialog that was opened from another dialog, which is gone then. */
let lastOnPage: HTMLElement | null = null;

/**
 * Radix returns the focus only to a DialogTrigger. DialogContent uses this for dialogs that are
 * opened in another way.
 */
export function useReturnFocus() {
  const previous = useRef<HTMLElement | null>(null);

  return {
    onOpenAutoFocus: () => {
      previous.current = focused();
      if (!previous.current?.closest('[role="dialog"]')) lastOnPage = previous.current;
    },
    onCloseAutoFocus: (event: Event) => {
      event.preventDefault();
      // Such as the button of a deleted model in the settings, which are still open
      const openDialog = Array.from(document.querySelectorAll<HTMLElement>('[role="dialog"]')).pop();
      (previous.current?.isConnected ? previous.current : openDialog ?? lastOnPage)?.focus();
    },
  };
}

/**
 * For onInteractOutside: closing a message or moving the window by the strip at the top of the overlay
 * must not close the dialog.
 */
export function ignoreMessages(event: Event) {
  if ((event.target as Element).closest('[data-sonner-toaster], [data-window-strip]')) event.preventDefault();
}
