/** The documents that src-tauri/src/help.rs gives, by the names of their files. All but the last one are in docs/ */
export interface HelpTopic {
  id: string;
  title: string;
  description: string;
  isMacOnly?: boolean;
}

export const HELP_TOPICS: HelpTopic[] = [
  { id: 'DICTATION', title: 'Dictation', description: 'Write by voice in any program: keys, modes, models, vocabulary and history.', isMacOnly: true },
  { id: 'RECORDING_WINDOW', title: 'Recording window', description: 'The small window over all programs, its styles and its keys.', isMacOnly: true },
  { id: 'MEETINGS', title: 'Meetings', description: 'Microphone, folders, notes, templates, continuing, importing and sharing.' },
  { id: 'SPEAKERS', title: 'Speakers', description: 'Who said what in a meeting, and the people of all meetings.' },
  { id: 'TASKS', title: 'Tasks', description: 'Who does what until when after a meeting, how to correct it, and what is sent.' },
  { id: 'CALLS', title: 'Calls and calendar', description: 'Offers to record when a call starts, and reminders of meetings.', isMacOnly: true },
  { id: 'AGENTS_BY_VOICE', title: 'Coding agents', description: 'Answer Claude Code, Codex and others by voice.', isMacOnly: true },
  { id: 'CLAUDE_SUMMARIES', title: 'Summaries by Claude', description: 'Summaries with your Claude account, and talking about a meeting in the Claude app.' },
  { id: 'CLAUDE_CONNECTION', title: 'Meetings and dictations in Claude', description: 'What Claude can read and change, and how to connect it.' },
  { id: 'UPDATES', title: 'Updates', description: 'Looking for a new version, what an update does, and what to allow again after it.', isMacOnly: true },
  { id: 'PRIVACY_POLICY', title: 'Privacy policy', description: 'What stays on this computer, and what is sent when you choose it.' },
];

/** The anchor of a heading, as GitHub makes it */
export const anchorOf = (heading: string) =>
  heading.trim().toLowerCase().replace(/[^\p{L}\p{N}\s-]/gu, '').replace(/\s/g, '-');

/** The headings of the second level, for the contents */
export const partsOf = (text: string) =>
  text.replace(/^```[\s\S]*?^```/gm, '').split('\n').filter((line) => line.startsWith('## ')).map((line) => line.slice(3).trim());

export type HelpLink = { topic: string; part: string | null } | { url: string };

/** Where a link in the document `from` leads. Null for the source code, which nobody has here. */
export function helpLink(href: string, from: string): HelpLink | null {
  if (/^https:\/\//.test(href)) return { url: href };
  const [, file, part] = /^(?:([A-Z_]+)\.md)?(?:#(.+))?$/.exec(href) ?? [];
  const topic = file ?? from;
  return (file || part) && HELP_TOPICS.some(({ id }) => id === topic) ? { topic, part: part ?? null } : null;
}
