import { useCallback, RefObject } from 'react';
import { MeetingSummary, Transcript } from '@/types';
import { BlockNoteSummaryViewRef } from '@/components/AISummary/BlockNoteSummaryView';
import { toast } from 'sonner';
import { invoke as invokeTauri } from '@tauri-apps/api/core';
import { discussInClaude } from '@/lib/discussInClaude';
import { hasVisibleSummaryContent } from '@/lib/summary-content';
import { loadAllTranscripts, meetingFile, summaryMarkdown, withTasksOf } from '@/lib/meetingFile';
import { notesWithoutTimes } from '@/lib/notesText';
import { speakersOf, transcriptLine } from '@/lib/speakers';
import { withoutTimes } from '@/lib/summaryTimes';
import { errorText } from '@/lib/utils';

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
  const fetchAllTranscripts = useCallback(async (meetingId: string): Promise<Transcript[] | null> => {
    try {
      return await loadAllTranscripts(meetingId);
    } catch (error) {
      console.error('❌ Error fetching all transcripts:', error);
      toast.error('Could not copy the transcript', { description: errorText(error), duration: 10_000 });
      return null;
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
    if (!allTranscripts) return;

    if (!allTranscripts.length) {
      toast.error('There is no transcript to copy');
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
    toast.success('Transcript copied');
  }, [meeting, meetingTitle, fetchAllTranscripts]);

  // Copy summary to clipboard
  const handleCopySummary = useCallback(async () => {
    if (!hasVisibleSummaryContent(aiSummary)) {
      toast.error('There is no summary to copy');
      return;
    }
    try {
      const summaryMarkdown = await withTasksOf(meeting.id, withoutTimes(await readSummary()));

      // If still no summary content, show message
      if (!summaryMarkdown.trim()) {
        console.error('❌ No summary content available to copy');
        toast.error('There is no summary to copy');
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
      toast.success('Summary copied');
    } catch (error) {
      console.error('❌ Failed to copy summary:', error);
      toast.error('Could not copy the summary', { description: errorText(error), duration: 10_000 });
    }
  }, [aiSummary, meetingTitle, meeting, readSummary]);

  const handleCopyNotes = useCallback(async (notes: string) => {
    try {
      await navigator.clipboard.writeText(notesWithoutTimes(notes));
      toast.success('Notes copied');
    } catch (error) {
      toast.error('Could not copy the notes', { description: errorText(error), duration: 10_000 });
    }
  }, []);

  /** Summary and transcript in a file: for a dialog of the system, for its menu of programs to share with, for the mouse, or for a program */
  const handleExport = useCallback(async (command: ExportCommand, program?: string) => {
    try {
      const file = await meetingFile({ id: meeting.id, title: meetingTitle, started: meeting.created_at }, await readSummary());
      const saved = await invokeTauri<string | null>(command, { ...file, ...(program && { program }) });
      if (saved) toast.success('Saved', { description: saved });
    } catch (error) {
      toast.error('Could not export the meeting', { description: String(error), duration: 10_000 });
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
    handleCopyNotes,
  };
}
