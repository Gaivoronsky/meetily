/** For a reason that another sentence follows. Not every error is one. */
export const asSentence = (text: string) => text.trim().replace(/([^.!?])$/, '$1.');

/** What Rust tells in whole sentences: the first one is the title, without its point, and the others stand below it. */
export function asMessage(text: string): [title: string, more: { description?: string }] {
  const [, title, description] = /^([\s\S]+?)[.!]\s+([\s\S]+)$/.exec(text.trim()) ?? [];
  return [title ?? text.trim().replace(/[.!]$/, ''), { description }];
}
