import React, { useEffect, useState } from 'react';
import Link from 'next/link';
import { invoke } from '@tauri-apps/api/core';
import ReactMarkdown from 'react-markdown';
import remarkGfm from 'remark-gfm';
import { EmptyState } from '@/components/Meetings/EmptyState';
import { anchorOf, helpLink, partsOf } from '@/lib/help';

/** The text of a heading, also with code or bold words in it */
function plain(node: React.ReactNode): string {
  if (Array.isArray(node)) return node.map(plain).join('');
  if (React.isValidElement<{ children?: React.ReactNode }>(node)) return plain(node.props.children);
  return typeof node === 'string' ? node : '';
}

const link = 'text-brand-ink no-underline hover:underline';
const goTo = (part: string) => document.getElementById(part)?.scrollIntoView();

function PartLink({ part, children }: { part: string; children: React.ReactNode }) {
  return <a href={`#${part}`} onClick={(event) => { event.preventDefault(); goTo(part); }} className={link}>{children}</a>;
}

interface HelpDocumentProps {
  topic: string;
  /** The anchor of the heading to go to */
  part: string | null;
  onLink: (url: string) => void;
}

/** A document of docs/, as it was when this version was built. */
export function HelpDocument({ topic, part, onLink }: HelpDocumentProps) {
  const [text, setText] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let isCurrent = true;
    invoke<string>('get_help', { document: topic })
      .then((found) => { if (isCurrent) setText(found); })
      .catch((reason) => { if (isCurrent) setError(String(reason)); });
    return () => { isCurrent = false; };
  }, [topic]);
  useEffect(() => {
    if (text && part) goTo(part);
  }, [text, part]);

  if (error) return <EmptyState title="Could not open this topic" description={<span className="selectable break-words">{error}</span>} />;
  if (!text) return null;
  const parts = partsOf(text);
  return (
    <>
      {parts.length > 3 && (
        <nav aria-label="Contents" className="flex flex-wrap gap-x-4 gap-y-1 rounded-card border border-line bg-card px-4 py-3 text-ctl">
          {parts.map((title) => <PartLink key={title} part={anchorOf(title)}>{title}</PartLink>)}
        </nav>
      )}
      <article className="selectable prose max-w-none break-words text-sm prose-headings:mb-2 prose-headings:mt-6 prose-headings:font-semibold prose-h2:text-lg prose-h3:text-sm prose-p:my-2 prose-ul:my-2 prose-ol:my-2 prose-li:my-1 prose-th:px-3 prose-th:py-2 prose-th:text-xs prose-th:font-medium prose-th:text-ink-muted prose-td:px-3 prose-td:py-2 prose-td:text-sm">
        <ReactMarkdown
          remarkPlugins={[remarkGfm]}
          components={{
            // The page has its title already
            h1: () => null,
            h2: ({ children }) => <h2 id={anchorOf(plain(children))}>{children}</h2>,
            h3: ({ children }) => <h3 id={anchorOf(plain(children))}>{children}</h3>,
            a: ({ href, children }) => {
              const target = helpLink(href ?? '', topic);
              if (!target) return <>{children}</>;
              if ('url' in target) {
                return <a href={target.url} onClick={(event) => { event.preventDefault(); onLink(target.url); }} className={link}>{children}</a>;
              }
              if (target.topic === topic && target.part) return <PartLink part={target.part}>{children}</PartLink>;
              return <Link href={`/feedback?topic=${target.topic}${target.part ? `&part=${target.part}` : ''}`} className={link}>{children}</Link>;
            },
            table: ({ children }) => (
              <div className="my-3 overflow-x-auto rounded-lg border"><table className="!my-0">{children}</table></div>
            ),
          }}
        >
          {text}
        </ReactMarkdown>
      </article>
    </>
  );
}
