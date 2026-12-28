export interface DictationReport {
  /** Newest first, only days with words */
  days: Array<{ day: string; words: number; duration_ms: number; count: number }>;
  /** The programs with the most words */
  places: Array<{ app_id: string | null; app_name: string; words: number }>;
}

/** Most people type about so many words in a minute */
export const USUAL_TYPING = 40;

const dayId = (date: Date) => `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, '0')}-${String(date.getDate()).padStart(2, '0')}`;
const dayBefore = (date: Date, days: number) => new Date(date.getFullYear(), date.getMonth(), date.getDate() - days);

/** The last days up to today, oldest first, also those without words */
export function lastDays(report: DictationReport, count: number, now = new Date()): Array<{ day: string; words: number }> {
  const words = new Map(report.days.map((day) => [day.day, day.words]));
  return Array.from({ length: count }, (_, index) => {
    const day = dayId(dayBefore(now, count - 1 - index));
    return { day, words: words.get(day) ?? 0 };
  });
}

/** Days in a row with dictations. Today still can follow. */
export function streak(report: DictationReport, now = new Date()): number {
  const days = new Set(report.days.map(({ day }) => day));
  let length = 0;
  for (let back = days.has(dayId(now)) ? 0 : 1; days.has(dayId(dayBefore(now, back))); back += 1) length += 1;
  return length;
}

export function totals(report: DictationReport, typing: number) {
  const words = report.days.reduce((sum, day) => sum + day.words, 0);
  const minutes = report.days.reduce((sum, day) => sum + day.duration_ms, 0) / 60_000;
  return {
    words,
    count: report.days.reduce((sum, day) => sum + day.count, 0),
    /** Words per minute */
    speed: minutes > 0 ? Math.round(words / Math.max(minutes, 1 / 60)) : 0,
    savedMinutes: Math.max(0, Math.round(words / typing - minutes)),
  };
}

/** Which words of the sample were typed, whatever is missing or wrong between them */
export function matchedWords(sample: string, typed: string): Set<number> {
  const [wanted, given] = [sample, typed].map((text) => text.split(/\s+/).filter(Boolean));
  // The longest common part, from the end to the start
  const best = Array.from({ length: wanted.length + 1 }, () => Array<number>(given.length + 1).fill(0));
  for (let w = wanted.length - 1; w >= 0; w -= 1) {
    for (let g = given.length - 1; g >= 0; g -= 1) best[w][g] = wanted[w] === given[g] ? best[w + 1][g + 1] + 1 : Math.max(best[w + 1][g], best[w][g + 1]);
  }
  const found = new Set<number>();
  for (let w = 0, g = 0; w < wanted.length && g < given.length;) {
    if (wanted[w] === given[g]) { found.add(w); w += 1; g += 1; } else if (best[w + 1][g] >= best[w][g + 1]) w += 1; else g += 1;
  }
  return found;
}

/** Words per minute as they are counted for typing: five letters are a word. Null with too many mistakes. */
export function typingSpeed(sample: string, typed: string, seconds: number): number | null {
  const words = sample.split(/\s+/);
  const found = matchedWords(sample, typed);
  if (seconds <= 0 || found.size < words.length * 0.8) return null;
  const letters = words.reduce((sum, word, index) => sum + (found.has(index) ? word.length + 1 : 0), 0);
  return Math.max(1, Math.round(letters / 5 / (seconds / 60)));
}
