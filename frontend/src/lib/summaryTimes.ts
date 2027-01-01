import type { Transcript } from '@/types';

// A bullet of a summary ends with the time at which it was said: "[05:12]", or "[75:12]" after more than an hour.
// See src-tauri/src/summary/times.rs

/** Somebody can also write "[1:15:12]" by hand */
const AT_END = /\s*\[(?:(\d{1,2}):)?(\d{1,3}):([0-5]\d)\]\s*$/;

/** An item of a list, and a further line of it. Anywhere else a time at the end is what somebody has typed */
const ITEM = /^\s*(?:[-*+•]|\d{1,3}[.)])\s/;
const MORE_OF_IT = /^\s+\S/;

/** The time at the end of a text, in seconds, and where it begins with the space before it */
export function timeAtEnd(text: string): { index: number; second: number } | null {
  const found = AT_END.exec(text);
  return found && { index: found.index, second: (Number(found[1] ?? 0) * 60 + Number(found[2])) * 60 + Number(found[3]) };
}

/** For a text that is read where no transcript is beside it */
export function withoutTimes(markdown: string): string {
  let isInItem = false;
  return markdown.split('\n').map((line) => {
    isInItem = ITEM.test(line) || (isInItem && MORE_OF_IT.test(line));
    return isInItem ? line.replace(AT_END, '') : line;
  }).join('\n');
}

/** The line that began then, or the nearest one: the text can be another one by now. Null without any times */
export function lineNear(lines: Transcript[], second: number): string | null {
  const distance = ({ audio_start_time: start }: Transcript) => (start == null ? Infinity : Math.abs(Math.floor(start) - second));
  const nearest = lines.reduce<Transcript | null>((best, line) => (distance(line) < (best ? distance(best) : Infinity) ? line : best), null);
  return nearest?.id ?? null;
}

/** The last line that began then or before. What was noted then is about it. The first one if there is none, null without any times */
export function lineBefore(lines: Transcript[], second: number): string | null {
  const timed = lines.filter(({ audio_start_time: start }) => start != null);
  return (timed.findLast(({ audio_start_time: start }) => Math.floor(start!) <= second) ?? timed[0])?.id ?? null;
}
