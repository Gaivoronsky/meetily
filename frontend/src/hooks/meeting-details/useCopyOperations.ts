import { useCallback, RefObject } from 'react';
import { MeetingSummary, Transcript } from '@/types';
import { BlockNoteSummaryViewRef } from '@/components/AISummary/BlockNoteSummaryView';
import { toast } from 'sonner';
import Analytics from '@/lib/analytics';
import { invoke as invokeTauri } from '@tauri-apps/api/core';
import { discussInClaude } from '@/lib/discussInClaude';
import { hasVisibleSummaryContent } from '@/lib/summary-content';
import { loadAllTranscripts, meetingFile, summaryMarkdown } from '@/lib/meetingFile';
import { speakersOf, transcriptLine } from '@/lib/speakers';

/** Only the last one needs a program, by its bundle identifier */
export type ExportCommand = 'share_meeting' | 'save_meeting_file' | 'drag_meeting' | 'open_meeting_in';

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
    return edited || summaryMarkdown(aiSummary);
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
      .map(t => `${transcriptLine(t, speakers)}  `)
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

  /** Summary and transcript in a file: for a dialog of the system, for its menu of programs to share with, for the mouse, or for a program */
  const handleExport = useCallback(async (command: ExportCommand, program?: string) => {
    try {
      const file = await meetingFile({ id: meeting.id, title: meetingTitle, started: meeting.created_at }, await readSummary());
      const saved = await invokeTauri<string | null>(command, { ...file, ...(program && { program }) });
      if (saved) toast.success('Saved', { description: saved });
    } catch (error) {
      toast.error('Could not export the meeting', { description: String(error) });
    }
  }, [readSummary, meeting, meetingTitle]);

  const handleDiscuss = useCallback(
    () => discussInClaude({ id: meeting.id, title: meetingTitle, started: meeting.created_at }, readSummary),
    [readSummary, meeting, meetingTitle],
  );

  return {
    handleExport,
    handleDiscuss,
    handleCopyTranscript,
    handleCopySummary,
  };
}
