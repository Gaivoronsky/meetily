import { invoke } from '@tauri-apps/api/core';

/** Fewer words do not get a summary that nobody has asked for */
const FEWEST_WORDS = 25;

/** Counts only as far as it has to. Chinese, Japanese and Thai have no spaces between the words. */
export function isTooShort(texts: string[]): boolean {
  const words = new Intl.Segmenter(undefined, { granularity: 'word' });
  let count = 0;
  for (const text of texts) {
    for (const { isWordLike } of words.segment(text)) {
      if (isWordLike && ++count >= FEWEST_WORDS) return false;
    }
  }
  return true;
}

/** Notes show that a meeting matters, also if little or nothing was said. */
export async function isWorthASummary(meetingId: string, texts: string[]): Promise<boolean> {
  if (!isTooShort(texts)) return true;
  return (await invoke<string>('get_meeting_notes', { meetingId })).trim() !== '';
}
