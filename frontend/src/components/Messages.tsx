'use client';

import { CircleCheck, CircleX, Loader2, TriangleAlert, X } from 'lucide-react';
import { Toaster } from 'sonner';
import { buttonVariants } from '@/components/ui/button';
import { cn } from '@/lib/utils';

/** The color is only in the icon. What only tells something has none. */
const ICONS = {
  success: <CircleCheck className="text-ok-ink" />,
  error: <CircleX className="text-danger-ink" />,
  warning: <TriangleAlert className="text-warn-ink" />,
  info: null,
  loading: <Loader2 className="animate-spin text-ink-muted" />,
  close: <X />,
};

// The first line is 24 px high, like the buttons
const LOOK = {
  // As wide as its text, in the middle of the window
  toast: 'inset-x-0 mx-auto flex w-fit max-w-full items-start gap-2 rounded-xl border border-line-strong bg-[var(--message)] py-1.5 pl-3 pr-1.5 text-sm text-ink shadow-[0_4px_18px_rgba(0,0,0,0.18)] focus-visible:[outline:2px_solid_hsl(var(--ring))]',
  // Sonner puts the spinner into the middle of it, out of the flow
  icon: 'relative flex h-6 shrink-0 items-center [&:has(.sonner-loader)]:min-w-4 [&_svg]:size-4',
  content: 'min-w-0 flex-1',
  title: 'py-[3px] leading-[18px]',
  description: 'selectable pb-1 text-ctl leading-4 text-ink-muted',
  actionButton: cn(buttonVariants({ variant: 'secondary', size: 'sm' }), 'my-auto ml-1 shrink-0'),
  cancelButton: cn(buttonVariants({ variant: 'ghost', size: 'sm' }), 'my-auto ml-1 shrink-0'),
  closeButton: cn(buttonVariants({ variant: 'ghost', size: 'icon' }), 'order-last size-6 shrink-0 rounded-full'),
};

/** What `toast` of sonner says. `top` is the height of what stays visible above. */
export function Messages({ top }: { top: number }) {
  return (
    // Below each other: of some behind one another only the first can be read. The end of a recording can bring five at once,
    // and the time of a message also runs while there is no place for it. No `theme`: the colors are ours
    <Toaster
      position="top-center" offset={{ top }} gap={8} expand visibleToasts={6} closeButton icons={ICONS}
      style={{ '--width': '420px' } as React.CSSProperties}
      toastOptions={{ unstyled: true, classNames: LOOK }}
    />
  );
}
