import React from 'react';
import { invoke } from '@tauri-apps/api/core';
import ReactMarkdown from 'react-markdown';
import remarkGfm from 'remark-gfm';
import { toast } from 'sonner';
import { cn } from '@/lib/utils';

/** In the browser */
export const openLink = (url: string) =>
  invoke('open_external_url', { url }).catch((error) => { toast.error('Could not open the link', { description: String(error) }); });

/** What is new in a version. It comes from the internet, so there is no HTML in it and no picture, and only links to sites. */
function Notes({ children }: { children: string }) {
  if (!children) return <p className="text-sm text-ink-muted">Nobody has written what is new.</p>;
  return (
    <div className="selectable prose max-w-none break-words text-sm [&>:first-child]:mt-0 prose-headings:mb-1 prose-headings:mt-3 prose-headings:text-sm prose-headings:font-semibold prose-p:my-1.5 prose-ul:my-1.5 prose-ol:my-1.5 prose-li:my-0.5">
      <ReactMarkdown
        skipHtml
        remarkPlugins={[remarkGfm]}
        disallowedElements={['img']}
        components={{
          a: ({ href, children }) => (/^https:\/\//.test(href ?? '')
            ? <a href={href} onClick={(event) => { event.preventDefault(); void openLink(href!); }} className="text-brand-ink no-underline hover:underline">{children}</a>
            : <>{children}</>),
        }}
      >
        {children}
      </ReactMarkdown>
    </div>
  );
}

/** The same in a box that scrolls. Mostly it has nothing to focus, so the keyboard could not scroll it without the box itself */
export function ReleaseNotes({ className, children }: { className: string; children: string }) {
  return (
    <div tabIndex={0} role="region" aria-label="What is new" className={cn('max-h-64 overflow-y-auto focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring', className)}>
      <Notes>{children}</Notes>
    </div>
  );
}
