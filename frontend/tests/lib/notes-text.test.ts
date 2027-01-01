import { expect, test } from 'bun:test';
import { notesBegunAt, notesWithoutTimes, readNotes, writeNotes } from '../../src/lib/notesText';

/** Each line as "depth type text @time" */
const outline = (text: string) => readNotes(text).lines.map(({ type, depth, text: words, time, level, checked, start }) => (
  [depth, type.replace('ListItem', ''), level, checked, start, JSON.stringify(words), time !== null && `@${time}`].filter((part) => part !== undefined && part !== false).join(' ')
));

test('every kind of line is read, with the items inside of items and the time at the end', () => {
  expect(outline('# After the call\n- Price 14 900 [04:06]\n  - early birds\n    - 20 % less [75:12]\n1. Ask Anna\n2. Ask Boris [00:00]\n- [ ] Call the bank [05:07]\n- [x] Book a table\nJust a thought [08:50]\n')).toEqual([
    '0 heading 1 "After the call"',
    '0 bullet "Price 14 900" @246', '1 bullet "early birds"', '2 bullet "20 % less" @4512',
    '0 numbered 1 "Ask Anna"', '0 numbered 2 "Ask Boris" @0',
    '0 check "Call the bank" @307', '0 check true "Book a table"',
    '0 paragraph "Just a thought" @530', '0 paragraph ""',
  ]);
});

test('what only looks like a mark or a time is text', () => {
  const texts = ['-5 degrees', '-', '* star', '+ plus', '#tag', '#### deep', '3) x', '0. x', '01. x', '2027. x', '[05:12]', ' [05:12]', 'text[05:12]', 'text [5:12]', 'text [05:72]', 'text [1:05:12]', 'text [05:12] ', '<b>x</b> \\ _y_ **z**'];
  expect(outline(texts.join('\n'))).toEqual(texts.map((text) => `0 paragraph ${JSON.stringify(text)}`));
  // A heading has no time, so this is a part of it
  expect(outline('# Final score [21:15]\n- [X] x\n- [05:12]')).toEqual(['0 heading 1 "Final score [21:15]"', '0 bullet "[X] x"', '0 bullet "[05:12]"']);
});

test('an item whose number the editor would change stays a text', () => {
  expect(outline('1. a\n3. x\n4. y\n5. z\n\n7. later\n  1. inside\n  2. too\n8. on\n8. again')).toEqual([
    '0 numbered 1 "a"', '0 paragraph "3. x"', '0 numbered 4 "y"', '0 numbered 5 "z"', '0 paragraph ""',
    '0 numbered 7 "later"', '1 numbered 1 "inside"', '1 numbered 2 "too"', '0 numbered 8 "on"', '0 paragraph "8. again"',
  ]);
});

test('a line is inside of the one above only if it can be', () => {
  // Spaces before a text stay there, unless it belongs to an item
  expect(outline('Anna\n  has a plan\n  - and a date\n- Boris\n  has none\n      - too deep\n  # Title')).toEqual([
    '0 paragraph "Anna"', '0 paragraph "  has a plan"', '1 bullet "and a date"',
    '0 bullet "Boris"', '1 paragraph "has none"', '1 paragraph "    - too deep"', '1 heading 1 "Title"',
  ]);
  expect(outline('  - first')).toEqual(['0 paragraph "  - first"']);
});

/** Always the same texts, so that a failure can be seen again */
function random(seed: number) {
  let state = seed;
  const next = (below: number) => {
    state = (state * 48271) % 2147483647;
    return state % below;
  };
  return { next, pick: <T>(from: readonly T[]) => from[next(from.length)] };
}

const PIECES = [
  'a', 'Договор', ' ', '  ', '   ', '\t', '\n', '\n', '\n', '\n\n\n\n\n', '\r\n', '\r', '- ', '-', '* ', '+ ', '1. ', '2. ', '3. ', '12. ', '100. ', '1) ', '# ', '## ', '### ', '#### ', '#tag',
  '- [ ] ', '- [x] ', '- [X] ', '[ ] ', '[] ', ' [05:12]', ' [75:12]', ' [105:00]', '[05:12]', ' [1:05:12]', ' [99:99]', '<b>', '&amp;', '\\', '_', '**', '`', '|', '> ', '---', '👩‍👩‍👧', '\u00a0', '\u2028', '\u200b', '\f', 'ё', 'é',
];

test('notes from before are the same after they were opened, whatever was typed', () => {
  const { next, pick } = random(2027);
  for (let i = 0; i < 20_000; i++) {
    const text = Array.from({ length: next(24) }, () => pick(PIECES)).join('');
    expect(writeNotes(readNotes(text))).toBe(text);
  }
  const long = Array.from({ length: 200 }, (_, i) => `${i}. line`).join('\r\n');
  for (const text of ['', '\n', '\n\n\n\n\n', 'a\r\nb\r\n', 'a\r\nb\nc', long]) expect(writeNotes(readNotes(text))).toBe(text);
});

test('the line ends of Windows do not get into the lines', () => {
  expect(outline('- a [05:12]\r\n- b\r\n')).toEqual(['0 bullet "a" @312', '0 bullet "b"', '0 paragraph ""']);
});

test('an empty line and a heading are saved without a time, and the numbers go on', () => {
  const line = { depth: 0, time: 312 } as const;
  expect(writeNotes({ lineEnd: '\n', lines: [
    { ...line, type: 'heading', level: 2, text: 'Plan' }, { ...line, type: 'bulletListItem', text: ' ' }, { ...line, type: 'numberedListItem', start: 3, text: 'a' },
    { ...line, type: 'bulletListItem', depth: 1, text: 'b' }, { ...line, type: 'numberedListItem', text: 'c' }, { ...line, type: 'paragraph', text: 'd', time: 4512 },
  ] })).toBe('## Plan\n-  \n3. a [05:12]\n  - b [05:12]\n4. c [05:12]\nd [75:12]');
});

test('a time is only saved where it is read as one, so it never becomes words', () => {
  const line = { type: 'paragraph', depth: 0, time: 312 } as const;
  const texts = ['# Plan', '### Plan', '-', '#', '1.', '- [ ]', '- Plan', '2. Plan', '-Plan'];
  const written = writeNotes({ lineEnd: '\n', lines: [...texts.map((text) => ({ ...line, text })), { ...line, type: 'bulletListItem', text: '[x]' }] });
  expect(written).toBe('# Plan\n### Plan\n-\n#\n1.\n- [ ]\n- Plan [05:12]\n2. Plan [05:12]\n-Plan [05:12]\n- [x]');
});

test('what is seen of a line is there again when the notes are opened', () => {
  const { next, pick } = random(312), types = ['paragraph', 'heading', 'bulletListItem', 'numberedListItem', 'checkListItem'] as const;
  const pieces = PIECES.filter((piece) => !/[\r\n]|\d\]$/.test(piece));
  for (let i = 0; i < 20_000; i++) {
    let depth = -1;
    const lines = Array.from({ length: 1 + next(5) }, () => (
      { type: pick(types), depth: depth = next(depth + 2), text: Array.from({ length: next(5) }, () => pick(pieces)).join(''), time: pick([null, 312]), level: 1 + next(3), checked: next(2) === 1, start: 1 + next(3) }
    ));
    const withoutTimes = (all: typeof lines) => writeNotes({ lines: all.map((line) => ({ ...line, time: null })), lineEnd: '\n' });
    const again = readNotes(writeNotes({ lines, lineEnd: '\n' })).lines as typeof lines;
    expect(withoutTimes(again)).toBe(withoutTimes(lines));
    // A time goes only with a line that cannot have one
    again.forEach(({ time }, index) => { if (time !== null) expect(time).toBe(lines[index].time!); });
  }
});

test('another program gets the notes without the times', () => {
  expect(notesWithoutTimes('- Price 14 900 [04:06]\n  - early birds [75:12]\n\n# Final score [21:15]\nAt 14:30')).toBe('- Price 14 900\n  - early birds\n\n# Final score [21:15]\nAt 14:30');
});

test('lines without a time can get one together', () => {
  expect(notesBegunAt('- a\n\nb [00:01]\n# c', 5)).toBe('- a [00:05]\n\nb [00:01]\n# c');
});
