/**
 * The notes of a meeting are text with one line for each block, also in the database and while something is recorded:
 * "- text", "1. text", "- [ ] text" and "- [x] text", with 2 more spaces for each item that it is inside of, and "# text" to
 * "### text". A line that was begun during the recording ends with its time, "[05:12]", or "[75:12]" after more than an hour.
 *
 * Everything else is a paragraph with its text as it is. So this is no Markdown, and whatever somebody has typed before there
 * were such notes comes back exactly as it was. A line only becomes an item if the same text is made of it again.
 */
export interface NoteLine {
  type: 'paragraph' | 'heading' | 'bulletListItem' | 'numberedListItem' | 'checkListItem';
  /** How many others it is inside of */
  depth: number;
  text: string;
  /** The second of the recording at which it was begun. A heading has one only until it is saved */
  time: number | null;
  level?: number;
  checked?: boolean;
  /** The number of an item. Only that of the first one in its list counts */
  start?: number;
}

export interface Notes {
  lines: NoteLine[];
  /** "\r\n" if the whole text comes from Windows */
  lineEnd: string;
}

const MARK = /^(?:- (?:\[([ x])\] )?|([1-9]\d{0,2})\. |(#{1,3}) )/;
const TIME = / \[(\d{2}|[1-9]\d{2,3}):([0-5]\d)\]$/;
const two = (value: number) => String(value).padStart(2, '0');

export const isItem = (type: string) => type.endsWith('ListItem');
export const hasWords = (text: string) => /\S/.test(text);

/** What is written at `depth`. `before` is the number of the item above it there */
function readLine(text: string, depth: number, before: number | undefined): NoteLine {
  const mark = MARK.exec(text);
  const number = mark?.[2] ? Number(mark[2]) : undefined;
  // "3. " after "1. " would become "2. "
  if (!mark || (number && before && number !== before + 1)) return withTime({ type: 'paragraph', depth, text, time: null });
  const rest = text.slice(mark[0].length);
  if (mark[3]) return { type: 'heading', level: mark[3].length, depth, text: rest, time: null };
  if (number) return withTime({ type: 'numberedListItem', depth, text: rest, time: null, start: number });
  if (mark[1]) return withTime({ type: 'checkListItem', checked: mark[1] === 'x', depth, text: rest, time: null });
  return withTime({ type: 'bulletListItem', depth, text: rest, time: null });
}

function withTime(line: NoteLine): NoteLine {
  const found = TIME.exec(line.text);
  const text = found && line.text.slice(0, found.index);
  // A time alone is a text
  return text && hasWords(text) ? { ...line, text, time: Number(found[1]) * 60 + Number(found[2]) } : line;
}

/** The line above at each depth, and its number. What comes next can be inside of the last one */
type Above = Array<{ type: string; number?: number }>;

/** What a whole line is there, and the next one is below it then */
function readBelow(above: Above, whole: string): NoteLine {
  let depth = Math.min(/^ */.exec(whole)![0].length >> 1, above.length);
  let line = readLine(whole.slice(depth * 2), depth, above[depth]?.number);
  // An item can be inside of anything, and something else only inside of an item
  while (depth > 0 && !isItem(line.type) && !isItem(above[depth - 1].type)) {
    depth -= 1;
    line = readLine(whole.slice(depth * 2), depth, above[depth]?.number);
  }
  above.splice(depth, Infinity, { type: line.type, number: numberOf(line, above[depth]?.number) });
  return line;
}

export function readNotes(text: string): Notes {
  const lineEnd = text.includes('\r\n') && !/(^|[^\r])\n/.test(text) ? '\r\n' : '\n';
  const above: Above = [];
  return { lines: text.split(lineEnd).map((whole) => readBelow(above, whole)), lineEnd };
}

/** As the editor counts: one more than the item above, and only the first one can begin elsewhere */
const numberOf = ({ type, start }: NoteLine, before: number | undefined) => (
  type !== 'numberedListItem' ? undefined : before ? before + 1 : start ?? 1
);

/** For lines that come below an item with the number `before`. One whose number does not go on from there is a text, as in `readNotes` */
export function withTypedNumbers(lines: NoteLine[], before?: number): NoteLine[] {
  const numbers = [before];
  return lines.map((line) => {
    const above = numbers[line.depth];
    const isText = line.type === 'numberedListItem' && above !== undefined && line.start !== above + 1;
    const typed: NoteLine = isText ? { ...line, type: 'paragraph', text: `${line.start}. ${line.text}` } : line;
    numbers.splice(line.depth, Infinity, numberOf(typed, above));
    return typed;
  });
}

export function writeNotes({ lines, lineEnd }: Notes): string {
  const numbers: Array<number | undefined> = [], above: Above = [];
  return lines.map((line) => {
    const { type, depth, text, time, level = 1, checked } = line;
    const number = numberOf(line, numbers[depth]);
    numbers.splice(depth, Infinity, number);
    const mark = { paragraph: '', heading: `${'#'.repeat(level)} `, bulletListItem: '- ', numberedListItem: `${number}. `, checkListItem: `- [${checked ? 'x' : ' '}] ` }[type];
    const plain = `${'  '.repeat(depth)}${mark}${text}`, timed = time === null ? plain : `${plain} [${two(Math.floor(time / 60))}:${two(time % 60)}]`;
    // Behind a title, also if that is a plain line here, and behind "-" alone the time would come back as words
    const whole = readBelow([...above], timed).time === time ? timed : plain;
    readBelow(above, whole);
    return whole;
  }).join(lineEnd);
}

/** For other programs */
export function notesWithoutTimes(text: string): string {
  const { lines, lineEnd } = readNotes(text);
  return writeNotes({ lines: lines.map((line) => ({ ...line, time: null })), lineEnd });
}

/** For lines that were typed where nobody has noted their time */
export function notesBegunAt(text: string, second: number): string {
  const { lines, lineEnd } = readNotes(text);
  return writeNotes({ lines: lines.map((line) => ({ ...line, time: line.time ?? second })), lineEnd });
}
