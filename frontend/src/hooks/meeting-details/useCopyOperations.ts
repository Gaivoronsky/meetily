import { useCallback, RefObject } from 'react';
import { MeetingSummary, Transcript } from '@/types';
import { BlockNoteSummaryViewRef } from '@/components/AISummary/BlockNoteSummaryView';
import { toast } from 'sonner';
import Analytics from '@/lib/analytics';
import { invoke as invokeTauri } from '@tauri-apps/api/core';
import { hasVisibleSummaryContent } from '@/lib/summary-content';
import { speakersOf, textWithSpeaker } from '@/lib/speakers';

// Format timestamps as recording-relative [MM:SS] instead of wall-clock time
const formatTime = (seconds: number | undefined, fallbackTimestamp: string): string => {
  if (seconds === undefined) {
    // For old transcripts without audio_start_time, use wall-clock time
    return fallbackTimestamp;
  }
  const totalSecs = Math.floor(seconds);
  const mins = Math.floor(totalSecs / 60);
  const secs = totalSecs % 60;
  return `[${mins.toString().padStart(2, '0')}:${secs.toString().padStart(2, '0')}]`;
};

async function loadAllTranscripts(meetingId: string): Promise<Transcript[]> {
  const read = (limit: number) => invokeTauri<{ transcripts: Transcript[]; total_count: number }>(
    'api_get_meeting_transcripts', { meetingId, limit, offset: 0 }
  );
  const { total_count } = await read(1);
  return total_count === 0 ? [] : (await read(total_count)).transcripts;
}

interface UseCopyOperationsProps {
  meeting: any;
  transcripts: Transcript[];
  meetingTitle: string;
  aiSummary: MeetingSummary | null;
  blockNoteSummaryRef: RefObject<BlockNoteSummaryViewRef>;
}

export function useCopyOperations({
  meeting,
  transcripts,
  meetingTitle,
  aiSummary,
  blockNoteSummaryRef,
}: UseCopyOperationsProps) {

  // Helper function to fetch ALL transcripts for copying (not just paginated data)
  const fetchAllTranscripts = useCallback(async (meetingId: string): Promise<Transcript[]> => {
    try {
      return await loadAllTranscripts(meetingId);
    } catch (error) {
      console.error('❌ Error fetching all transcripts:', error);
      toast.error('Failed to fetch transcripts for copying');
      return [];
    }
  }, []);

  /** The summary as it is on the page, also with changes that are not saved yet */
  const readSummary = useCallback(async (): Promise<string> => {
    const edited = await blockNoteSummaryRef.current?.getMarkdown?.();
    if (edited) return edited;
    if (aiSummary && typeof aiSummary.markdown === 'string' && aiSummary.markdown) return aiSummary.markdown;
    // Older summaries have sections
    return Object.entries(aiSummary ?? {})
      .filter(([key]) => !['markdown', 'summary_json', '_section_order', 'MeetingName'].includes(key))
      .map(([, section]) => (section && typeof section === 'object' && 'title' in section && 'blocks' in section
        ? `## ${section.title}\n\n${section.blocks.map((block: any) => `- ${block.content}`).join('\n')}`
        : ''))
      .filter((section) => section.trim())
      .join('\n\n');
  }, [aiSummary, blockNoteSummaryRef]);

  // Copy transcript to clipboard
  const handleCopyTranscript = useCallback(async () => {
    // CHANGE: Fetch ALL transcripts from database, not from pagination state
    console.log('📊 Fetching all transcripts for copying...');
    const allTranscripts = await fetchAllTranscripts(meeting.id);

    if (!allTranscripts.length) {
      const error_msg = 'No transcripts available to copy';
      console.log(error_msg);
      toast.error(error_msg);
      return;
    }

    console.log(`✅ Copying ${allTranscripts.length} transcripts to clipboard`);

    const header = `# Transcript of the Meeting: ${meeting.id} - ${meetingTitle ?? meeting.title}\n\n`;
    const date = `## Date: ${new Date(meeting.created_at).toLocaleDateString()}\n\n`;
    const speakers = await speakersOf(meeting.id, allTranscripts);
    const fullTranscript = allTranscripts
      .map(t => `${formatTime(t.audio_start_time, t.timestamp)} ${textWithSpeaker(t, speakers)}  `)
      .join('\n');

    await navigator.clipboard.writeText(header + date + fullTranscript);
    toast.success("Transcript copied to clipboard");

    // Track copy analytics
    const wordCount = allTranscripts
      .map(t => t.text.split(/\s+/).length)
      .reduce((a, b) => a + b, 0);

    await Analytics.trackCopy('transcript', {
      meeting_id: meeting.id,
      transcript_length: allTranscripts.length.toString(),
      word_count: wordCount.toString()
    });
  }, [meeting, meetingTitle, fetchAllTranscripts]);

  // Copy summary to clipboard
  const handleCopySummary = useCallback(async () => {
    if (!hasVisibleSummaryContent(aiSummary)) {
      toast.error('No summary content available to copy');
      return;
    }
    try {
      const summaryMarkdown = await readSummary();

      // If still no summary content, show message
      if (!summaryMarkdown.trim()) {
        console.error('❌ No summary content available to copy');
        toast.error('No summary content available to copy');
        return;
      }

      // Build metadata header
      const header = `# Meeting Summary: ${meetingTitle}\n\n`;
      const metadata = `**Meeting ID:** ${meeting.id}\n**Date:** ${new Date(meeting.created_at).toLocaleDateString('en-US', {
        year: 'numeric',
        month: 'long',
        day: 'numeric',
        hour: '2-digit',
        minute: '2-digit'
      })}\n**Copied on:** ${new Date().toLocaleDateString('en-US', {
        year: 'numeric',
        month: 'long',
        day: 'numeric',
        hour: '2-digit',
        minute: '2-digit'
      })}\n\n---\n\n`;

      const fullMarkdown = header + metadata + summaryMarkdown;
      await navigator.clipboard.writeText(fullMarkdown);

      console.log('✅ Successfully copied to clipboard!');
      toast.success("Summary copied to clipboard");

      // Track copy analytics
      await Analytics.trackCopy('summary', {
        meeting_id: meeting.id,
        has_markdown: (!!aiSummary && 'markdown' in aiSummary).toString()
      });
    } catch (error) {
      console.error('❌ Failed to copy summary:', error);
      toast.error("Failed to copy summary");
    }
  }, [aiSummary, meetingTitle, meeting, readSummary]);

  /** Summary and transcript in a file: for a dialog of the system, or for its menu of programs to share with */
  const handleExport = useCallback(async (command: 'share_meeting' | 'save_meeting_file') => {
    try {
      // Not a file without the transcript, if it cannot be read
      const all = await loadAllTranscripts(meeting.id);
      const speakers = await speakersOf(meeting.id, all);
      const summary = (await readSummary()).trim();
      const parts = [
        `# ${meetingTitle}`,
        new Date(meeting.created_at).toLocaleString(undefined, { dateStyle: 'long', timeStyle: 'short' }),
        summary && `## Summary\n\n${summary}`,
        all.length > 0 && `## Transcript\n\n${all.map((line) => `${formatTime(line.audio_start_time, line.timestamp)} ${textWithSpeaker(line, speakers)}`).join('\n\n')}`,
      ];
      const saved = await invokeTauri<string | null>(command, { title: meetingTitle, text: `${parts.filter(Boolean).join('\n\n')}\n` });
      if (saved) toast.success('Saved', { description: saved });
    } catch (error) {
      toast.error('Could not export the meeting', { description: String(error) });
    }
  }, [readSummary, meeting, meetingTitle]);

  return {
    handleExport,
    handleCopyTranscript,
    handleCopySummary,
  };
}
