import { formatDuration } from '@/lib/time';

/** The time of a line in an editor, which draws it at the right edge. Without `onShow` there is nothing that it could lead to */
export function lineTime(second: number, onShow?: () => void): HTMLElement {
  const time = document.createElement(onShow ? 'button' : 'span');
  time.className = 'line-time';
  time.textContent = formatDuration(second);
  if (!onShow) return time;
  (time as HTMLButtonElement).type = 'button';
  time.title = 'Show in the transcript';
  time.addEventListener('mousedown', (event) => event.preventDefault());
  time.addEventListener('click', onShow);
  return time;
}
