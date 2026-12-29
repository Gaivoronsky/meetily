import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, test } from 'bun:test';
import { anchorOf, HELP_TOPICS, helpLink, partsOf } from '../../src/lib/help';

const docs = join(import.meta.dir, '../../../docs');
const rust = readFileSync(join(import.meta.dir, '../../src-tauri/src/help.rs'), 'utf8');
/** The parts about the code, which the app leaves out */
const hidden = [.../NOT_SHOWN: [^=]*= \[(.*)\]/.exec(rust)![1].matchAll(/"(.+?)"/g)].map(([, heading]) => heading);
const files = readdirSync(docs);
/** The privacy policy stands where people look for it in a repository */
const place = (id: string) => (files.includes(`${id}.md`) ? join(docs, `${id}.md`) : join(docs, '..', `${id}.md`));
const read = (id: string) => readFileSync(place(id), 'utf8').split(/^(?=## )/m).filter((part) => !hidden.includes(part.split('\n')[0])).join('');
const headings = (text: string) => text.split('\n').filter((line) => /^#{2,3} /.test(line)).map((line) => anchorOf(line.replace(/^#+ /, '')));

test('every topic has its document in the app', () => {
  expect(hidden).toContain('## Code');
  for (const { id } of HELP_TOPICS) {
    expect(existsSync(place(id))).toBe(true);
    expect(rust).toContain(`("${id}", include_str!`);
  }
});

test('every link between the topics leads to a heading', () => {
  for (const { id } of HELP_TOPICS) {
    for (const [, href] of read(id).matchAll(/\]\(([^)]+)\)/g)) {
      const target = helpLink(href, id);
      if (target && 'topic' in target && target.part) expect([href, headings(read(target.topic)).includes(target.part)]).toEqual([href, true]);
    }
  }
});

test('a link leads to a topic, a site or nowhere', () => {
  expect(helpLink('MEETINGS.md#share-and-save', 'CALLS')).toEqual({ topic: 'MEETINGS', part: 'share-and-save' });
  expect(helpLink('SPEAKERS.md', 'CALLS')).toEqual({ topic: 'SPEAKERS', part: null });
  expect(helpLink('#calendar', 'CALLS')).toEqual({ topic: 'CALLS', part: 'calendar' });
  expect(helpLink('https://example.com/a', 'CALLS')).toEqual({ url: 'https://example.com/a' });
  // Not in the app
  for (const href of ['../frontend/src/lib/shortcut.ts', 'TINYASR.md', 'javascript:alert(1)', 'file:///etc/hosts', '']) expect(helpLink(href, 'CALLS')).toBeNull();
});

test('the contents leave out what only looks like a heading', () => {
  expect(partsOf('# A\n## Use\ntext\n```\n## Not this\n```\n### Nor this\n## A “script”, after it')).toEqual(['Use', 'A “script”, after it']);
  expect(anchorOf('A “script”, after it')).toBe('a-script-after-it');
});
