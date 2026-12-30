import { readFileSync } from 'node:fs';
import { dirname, join, normalize } from 'node:path';
import { expect, test } from 'bun:test';
import { anchorOf } from '../../src/lib/help';

const root = join(import.meta.dir, '../../..');
/** What is in the repository, or will be with the next commit. GitHub is strict about capitals, and the disk of a Mac is not. */
const listed = Bun.spawnSync(['git', 'ls-files', '-z', '--cached', '--others', '--exclude-standard'], { cwd: root }).stdout.toString().split('\0');
const files = new Set(listed.filter((file) => file && Bun.file(join(root, file)).size > 0));
const folders = new Set([...files].flatMap((file) => file.split('/').slice(0, -1).map((_, index, parts) => parts.slice(0, index + 1).join('/'))));
const documents = [...files].filter((file) => file.endsWith('.md'));

const withoutCode = (text: string) => text.replace(/^```[\s\S]*?^```/gm, '').replace(/`[^`\n]*`/g, '');
/** In Markdown, there also at the end of a document, and in HTML */
const LINKS = [/\]\(<?([^)\s>]+)>?(?: "[^"]*")?\)/g, /^ {0,3}\[[^\]]+\]: +<?([^\s>]+)/gm, /\b(?:href|src|srcset)="([^"]+)"/g];
const linksOf = (text: string) => LINKS.flatMap((link) => [...withoutCode(text).matchAll(link)].map(([, href]) => href));

/** Of all headings. If two are the same, GitHub puts a number behind the second one. */
function anchorsOf(text: string): string[] {
  const seen = new Map<string, number>();
  return [...text.replace(/^```[\s\S]*?^```/gm, '').matchAll(/^#{1,6} (.+)$/gm)].map(([, heading]) => {
    const anchor = anchorOf(heading.replace(/\[([^\]]*)\]\([^)]*\)/g, '$1'));
    const count = seen.get(anchor) ?? 0;
    seen.set(anchor, count + 1);
    return count ? `${anchor}-${count}` : anchor;
  });
}

const read = (file: string) => readFileSync(join(root, file), 'utf8');
/** Why a link of the document leads nowhere, or null */
function problem(document: string, href: string): string | null {
  if (/^[a-z][a-z\d+.-]*:/i.test(href)) return null;
  const [path, part] = decodeURI(href).split('#');
  const target = path ? normalize(join(dirname(document), path)).replace(/\/$/, '') : document;
  if (target !== '.' && !files.has(target) && !folders.has(target)) return 'no such file';
  if (part === undefined) return null;
  return target.endsWith('.md') && anchorsOf(read(target)).includes(part) ? null : 'no such heading';
}

test('every relative link in a document leads somewhere', () => {
  const links = documents.flatMap((document) => linksOf(read(document)).map((href) => ({ document, href })));
  expect(links.flatMap(({ document, href }) => { const why = problem(document, href); return why ? [`${document}: ${href}, ${why}`] : []; })).toEqual([]);
  // It has really looked at them
  for (const document of ['README.md', 'AGENTS.md', 'docs/MEETINGS.md', '.github/workflows/WORKFLOWS_OVERVIEW.md', 'frontend/README.md']) expect(documents).toContain(document);
  expect(links.filter(({ href }) => href.includes('#')).length).toBeGreaterThan(50);
  expect(links.map(({ href }) => href)).toContain('docs/images/home.png');
});

test('a wrong link is found', () => {
  expect(problem('README.md', 'docs/MEETINGS.md#retranscribe')).toBeNull();
  expect(problem('docs/MEETINGS.md', '../frontend/src/')).toBeNull();
  expect(problem('docs/MEETINGS.md', 'https://example.com/nothing#there')).toBeNull();
  expect(problem('README.md', 'docs/Meetings.md')).toBe('no such file');
  expect(problem('docs/MEETINGS.md', 'README.md')).toBe('no such file');
  expect(problem('README.md', 'docs/MEETINGS.md#nothing')).toBe('no such heading');
  expect(anchorsOf('# One `two`, three\n```\n# not this\n```\n## [Same](a.md)\n### Same')).toEqual(['one-two-three', 'same', 'same-1']);
  expect(linksOf('[a](b.md "c") `[d](e.md)`\n<img src="f.png">\n[g]: h.md')).toEqual(['b.md', 'h.md', 'f.png']);
});
