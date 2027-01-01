import { useState, useCallback, useRef, useEffect } from 'react';
import { MeetingSummary, Summary, Transcript } from '@/types';
import { BlockNoteSummaryViewRef } from '@/components/AISummary/BlockNoteSummaryView';
import { CurrentMeeting, useSidebar } from '@/components/Sidebar/SidebarProvider';
import { invoke as invokeTauri } from '@tauri-apps/api/core';
import { toast } from 'sonner';
import { useUnfinished } from '@/hooks/useUnfinished';
import { hasVisibleSummaryContent } from '@/lib/summary-content';

interface UseMeetingDataProps {
  meeting: any;
  summaryData: MeetingSummary | null;
  onMeetingUpdated?: () => Promise<void>;
}

export function useMeetingData({ meeting, summaryData, onMeetingUpdated }: UseMeetingDataProps) {
  // State
  // Use prop directly since summary generation fetches transcripts independently
  const transcripts = meeting.transcripts;
  const [meetingTitle, setMeetingTitle] = useState(meeting.title || '+ New Call');
  const [aiSummary, setAiSummary] = useState<MeetingSummary | null>(summaryData);
  const [summaryVersion, setSummaryVersion] = useState(0);
  const [isSaving, setIsSaving] = useState(false);
  const [isSummaryDirty, setIsSummaryDirty] = useState(false);
  useUnfinished('summary', isSummaryDirty);

  const latestSummaryRef = useRef(aiSummary);
  latestSummaryRef.current = aiSummary;

  // Ref for BlockNoteSummaryView
  const blockNoteSummaryRef = useRef<BlockNoteSummaryViewRef>(null);

  // Sidebar context
  const { setCurrentMeeting, setMeetings, meetings: sidebarMeetings } = useSidebar();

  // Sync aiSummary state when summaryData prop changes (fixes display of fetched summaries)
  useEffect(() => {
    console.log('[useMeetingData] Syncing summary data from prop:', summaryData ? 'present' : 'null');
    setAiSummary(summaryData);
  }, [summaryData]); // Only trigger when parent prop changes, not when aiSummary changes

  /** Shows another summary instead of the current one and its edits. */
  const replaceSummary = useCallback((summary: MeetingSummary | null) => {
    setAiSummary(summary);
    setSummaryVersion((version) => version + 1);
  }, []);

  /** Edits of a summary in the old format. The other editors keep their edits themselves. */
  const handleSummaryChange = useCallback((newSummary: Summary) => {
    setAiSummary(newSummary);
    setIsSummaryDirty(true);
  }, []);

  const handleSaveSummary = useCallback(async (summary: MeetingSummary) => {
    if (!hasVisibleSummaryContent(summary)) {
      throw new Error('Summary contains no visible content to save.');
    }

    const formattedSummary = 'markdown' in summary || 'summary_json' in summary
      ? summary
      : { MeetingName: meetingTitle, ...summary };
    await invokeTauri('api_save_meeting_summary', {
      meetingId: meeting.id,
      summary: formattedSummary,
    });
  }, [meeting.id, meetingTitle]);

  const saveAllChanges = useCallback(async () => {
    setIsSaving(true);
    try {
      // Save BlockNote editor changes if dirty
      if (blockNoteSummaryRef.current?.isDirty) {
        await blockNoteSummaryRef.current.saveSummary();
      } else if (aiSummary) {
        await handleSaveSummary(aiSummary);
        // What was typed meanwhile is not saved yet
        if (latestSummaryRef.current === aiSummary) setIsSummaryDirty(false);
      }

    } catch (error) {
      console.error('Failed to save changes:', error);
      toast.error('Could not save the changes', { description: String(error), duration: 15_000 });
    } finally {
      setIsSaving(false);
    }
  }, [aiSummary, handleSaveSummary]);

  // Update meeting title from external source (e.g., AI summary)
  const updateMeetingTitle = useCallback((newTitle: string) => {
    setMeetingTitle(newTitle);
    const updatedMeetings = sidebarMeetings.map((m: CurrentMeeting) =>
      m.id === meeting.id ? { id: m.id, title: newTitle } : m
    );
    setMeetings(updatedMeetings);
    setCurrentMeeting({ id: meeting.id, title: newTitle });
  }, [meeting.id, sidebarMeetings, setMeetings, setCurrentMeeting]);

  const renameMeeting = useCallback(async (title: string) => {
    try {
      await invokeTauri('api_save_meeting_title', { meetingId: meeting.id, title });
    } catch (error) {
      toast.error('Could not rename the meeting', { description: String(error) });
      throw error;
    }
    updateMeetingTitle(title);
  }, [meeting.id, updateMeetingTitle]);

  return {
    // State
    transcripts,
    meetingTitle,
    aiSummary,
    summaryVersion,
    isSaving,
    isSummaryDirty,
    blockNoteSummaryRef,

    // Setters
    setAiSummary: replaceSummary,
    setIsSummaryDirty,

    // Handlers
    handleSummaryChange,
    handleSaveSummary,
    saveAllChanges,
    updateMeetingTitle,
    renameMeeting,
  };
}
