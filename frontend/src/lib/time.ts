/** Seconds as "05:12", or "1:05:12" from an hour on. */
export function formatDuration(seconds: number): string {
  const total = Math.max(0, Math.floor(seconds));
  const hours = Math.floor(total / 3600);
  const minutes = String(Math.floor(total / 60) % 60).padStart(2, '0');
  const rest = String(total % 60).padStart(2, '0');
  return hours > 0 ? `${hours}:${minutes}:${rest}` : `${minutes}:${rest}`;
}

const startOfDay = (date: Date) => new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime();

/** "Today", "Yesterday", "Monday" in the last week, then "Nov 27" and "Nov 27, 2025". */
export function dayLabel(date: Date, now = new Date()): string {
  const days = Math.round((startOfDay(now) - startOfDay(date)) / 86_400_000);
  if (days === 0) return 'Today';
  if (days === 1) return 'Yesterday';
  if (days > 1 && days < 7) return date.toLocaleDateString('en-US', { weekday: 'long' });
  return date.toLocaleDateString('en-US', {
    month: 'short', day: 'numeric', year: date.getFullYear() === now.getFullYear() ? undefined : 'numeric',
  });
}

/** "14:05" or "2:05 PM", as the computer is set up. */
export const timeOfDay = (date: Date) => date.toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' });

/** When a meeting began: "Yesterday, 14:05" */
export function startInWords(started: string | null): string {
  if (!started) return 'Unknown date';
  const date = new Date(started);
  return `${dayLabel(date)}, ${timeOfDay(date)}`;
}

/** Length of a meeting: "42 s", "17 min", "1 h 30 min". */
export function meetingLength(seconds: number): string {
  if (seconds < 60) return `${Math.round(seconds)} s`;
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `${minutes} min`;
  return minutes % 60 === 0 ? `${minutes / 60} h` : `${Math.floor(minutes / 60)} h ${minutes % 60} min`;
}

/** Consecutive items of the same day under one label. Items without a date come last. */
export function groupByDay<T extends { started: string | null }>(items: T[], now = new Date()): Array<{ day: string; items: T[] }> {
  const groups: Array<{ day: string; items: T[] }> = [];
  const dated = items.filter(({ started }) => started);
  for (const item of [...dated, ...items.filter(({ started }) => !started)]) {
    const day = item.started ? dayLabel(new Date(item.started), now) : 'Unknown date';
    if (groups.at(-1)?.day === day) groups.at(-1)!.items.push(item);
    else groups.push({ day, items: [item] });
  }
  return groups;
}

/** Meetings since Monday: how many, and how long together. */
export function thisWeek(items: Array<{ started: string | null; seconds: number }>, now = new Date()): { count: number; seconds: number } {
  const monday = new Date(now.getFullYear(), now.getMonth(), now.getDate() - (now.getDay() + 6) % 7);
  const recent = items.filter(({ started }) => started && new Date(started) >= monday);
  return { count: recent.length, seconds: recent.reduce((total, { seconds }) => total + seconds, 0) };
}
