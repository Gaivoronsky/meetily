import { invoke } from '@tauri-apps/api/core';
import type { MeetingSummary, SummaryProcessResponse, Transcript } from '@/types';
import { speakersOf, transcriptLine } from '@/lib/speakers';
import { parseSummaryContent } from '@/lib/summary-content';
import { TasksAPI, withOpenTasks } from '@/lib/tasks';

// A meeting as Markdown, for saving, sharing, opening in a program, dragging and discussing it in Claude

export async function loadAllTranscripts(meetingId: string): Promise<Transcript[]> {
  const read = (limit: number) => invoke<{ transcripts: Transcript[]; total_count: number }>(
    'api_get_meeting_transcripts', { meetingId, limit, offset: 0 }
  );
  const { total_count } = await read(1);
  return total_count === 0 ? [] : (await read(total_count)).transcripts;
}

/** Empty if there is none, or if only the editor on the page of the meeting can read it */
export function summaryMarkdown(summary: MeetingSummary | null): string {
  if (summary && typeof summary.markdown === 'string' && summary.markdown) return summary.markdown;
  // Older summaries have sections
  return Object.entries(summary ?? {})
    .filter(([key]) => !['markdown', 'summary_json', '_section_order', 'MeetingName'].includes(key))
    .map(([, section]) => (section && typeof section === 'object' && 'title' in section && 'blocks' in section
      ? `## ${section.title}\n\n${section.blocks.map((block: any) => `- ${block.content}`).join('\n')}`
      : ''))
    .filter((section) => section.trim())
    .join('\n\n');
}

export interface Meeting {
  id: string;
  title: string;
  /** null: nobody knows */
  started: string | null;
}

export const withTasksOf = async (meetingId: string, summary: string) => (
  summary.trim() && withOpenTasks(summary.trim(), (await TasksAPI.ofMeeting(meetingId)).tasks)
);

/** `all` is the whole transcript. Without the private notes, which belong to the user alone. */
export async function meetingText({ id, title, started }: Meeting, summary: string, all: Transcript[]): Promise<string> {
  const speakers = await speakersOf(id, all);
  const withTasks = await withTasksOf(id, summary);
  const parts = [
    `# ${title}`,
    started && new Date(started).toLocaleString(undefined, { dateStyle: 'long', timeStyle: 'short' }),
    withTasks && `## Summary\n\n${withTasks}`,
    all.length > 0 && `## Transcript\n\n${all.map((line) => transcriptLine(line, speakers)).join('\n\n')}`,
  ];
  return `${parts.filter(Boolean).join('\n\n')}\n`;
}

export async function meetingFile(meeting: Meeting, summary: string): Promise<{ title: string; text: string }> {
  // Not a file without the transcript, if it cannot be read
  return { title: meeting.title, text: await meetingText(meeting, summary, await loadAllTranscripts(meeting.id)) };
}

/** For a list, where the summary is not on the page */
export async function savedSummary(meetingId: string): Promise<string> {
  const { data } = await invoke<SummaryProcessResponse>('api_get_summary', { meetingId });
  const summary = parseSummaryContent(data);
  const text = summaryMarkdown(summary);
  if (summary && !text) throw new Error('Open the meeting and do it from there');
  return text;
}

export async function savedMeetingFile(meeting: Meeting): Promise<{ title: string; text: string }> {
  return meetingFile(meeting, await savedSummary(meeting.id));
}
