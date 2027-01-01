"use client"
import { useSidebar } from "@/components/Sidebar/SidebarProvider";
import { useState, useEffect, useCallback, useRef, Suspense } from "react";
import { MeetingSummary, Program, SummaryProcessResponse, Transcript } from "@/types";
import PageContent from "./page-content";
import Link from "next/link";
import { useSearchParams } from "next/navigation";
import { invoke } from "@tauri-apps/api/core";
import { AlertCircle, Loader2 } from "lucide-react";
import { BackButton } from "@/components/MeetingDetails/MeetingHeader";
import { Button } from "@/components/ui/button";
import { PageHeader } from "@/components/ui/page-header";
import { useConfig } from "@/contexts/ConfigContext";
import { useMeetingStage } from "@/contexts/MeetingStageContext";
import { useSpeakerJob, useSpeakerQueue } from "@/contexts/SpeakerQueueContext";
import { usePaginatedTranscripts } from "@/hooks/usePaginatedTranscripts";
import { useUnfinished } from "@/hooks/useUnfinished";
import { NO_SUMMARY_WORK } from "@/lib/meetingStage";
import { parseSummaryContent } from "@/lib/summary-content";
import { isWorthASummary } from "@/lib/summaryInput";

interface MeetingDetailsResponse {
  id: string;
  title: string;
  created_at: string;
  updated_at: string;
  transcripts: Transcript[];
  folder_path?: string;
  program?: Program;
}

/** The page before a meeting is shown. */
function EmptyPage({ goesBack = false, children }: { goesBack?: boolean; children: React.ReactNode }) {
  return (
    <div className="flex h-full flex-col">
      <PageHeader className="border-b pl-3" leading={<BackButton goesBack={goesBack} />} />
      <div className="flex flex-1 flex-col items-center justify-center p-8 text-center">{children}</div>
    </div>
  );
}

function LoadingPage({ goesBack }: { goesBack?: boolean }) {
  return (
    <EmptyPage goesBack={goesBack}>
      <p role="status" className="flex items-center gap-2 text-sm text-ink-muted">
        <Loader2 className="size-4 animate-spin" /> Loading the meeting...
      </p>
    </EmptyPage>
  );
}

function MeetingDetailsContent() {
  const searchParams = useSearchParams();
  const meetingId = searchParams.get('id');
  const source = searchParams.get('source'); // Check if navigated from recording
  /** Where to open the transcript */
  const firstLine = searchParams.get('line');
  // The page of a person and the list of tasks open a meeting so, and the list of meetings does not
  const goesBack = firstLine !== null || searchParams.has('from');
  /** Where a task beside the transcript leads to. `times`: how often one was clicked, because it can be the same one again */
  const [taskLine, setTaskLine] = useState<{ id: string | null; times: number }>({ id: null, times: 0 });
  const lineId = taskLine.id ?? firstLine;
  const { setCurrentMeeting, refetchMeetings } = useSidebar();
  const { isAutoSummary, rewritesContinued } = useConfig(); // Get auto-summary toggle state
  const speakerQueue = useSpeakerQueue();
  const waitsForSpeakers = useSpeakerJob(meetingId) !== null;
  const [meetingDetails, setMeetingDetails] = useState<MeetingDetailsResponse | null>(null);
  /** Null on a loaded page: it could not be read, and there can be one */
  const [summaryResponse, setSummaryResponse] = useState<SummaryProcessResponse | null>(null);
  const [meetingSummary, setMeetingSummary] = useState<MeetingSummary | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [isLoading, setIsLoading] = useState<boolean>(true);
  const [shouldAutoGenerate, setShouldAutoGenerate] = useState<boolean>(false);
  const [hasCheckedAutoGen, setHasCheckedAutoGen] = useState<boolean>(false);
  /** The meeting was continued. A summary that nobody has changed by hand is written again by itself */
  const canRewrite = !!summaryResponse?.first_part_only && !summaryResponse.first_part_only.may_be_edited
    && !['pending', 'processing'].includes(summaryResponse.status);

  // Use pagination hook for efficient transcript loading
  const {
    metadata,
    segments,
    transcripts,
    isLoading: isLoadingTranscripts,
    isLoadingMore,
    hasMore,
    totalCount,
    loadedCount,
    loadMore,
    loadMoreFailed,
    refetch,
    error: transcriptError,
  } = usePaginatedTranscripts({ meetingId: meetingId || '', lineId, lineTimes: taskLine.times });

  // Check if gemma3:1b model is available in Ollama
  const checkForGemmaModel = useCallback(async (): Promise<boolean> => {
    try {
      const models = await invoke('get_ollama_models', { endpoint: null }) as any[];
      const hasGemma = models.some((m: any) => m.name === 'gemma3:1b');
      console.log('🔍 Checked for gemma3:1b:', hasGemma);
      return hasGemma;
    } catch (error) {
      console.error('❌ Failed to check Ollama models:', error);
      return false;
    }
  }, []);

  // Set up auto-generation - respects DB as source of truth
  const setupAutoGeneration = useCallback(async (texts: string[]) => {
    if (hasCheckedAutoGen) return; // Only check once

    // Only auto-generate if navigated from recording, or if the summary waited for the speakers
    const waitedForSpeakers = !!meetingId && !!speakerQueue?.takeSummaryDue(meetingId);
    if (source !== 'recording' && !waitedForSpeakers) {
      console.log('Not from recording navigation, skipping auto-generation');
      setHasCheckedAutoGen(true);
      return;
    }

    // Respect user's auto-summary toggle preference
    if (!isAutoSummary && !(canRewrite && rewritesContinued)) {
      console.log('Auto-summary is disabled in settings');
      setHasCheckedAutoGen(true);
      return;
    }

    try {
      if (canRewrite) {
        // It may have been changed while the speakers were identified
        const { first_part_only: now } = await invoke<SummaryProcessResponse>('api_get_summary', { meetingId });
        if (!now || now.may_be_edited) {
          setHasCheckedAutoGen(true);
          return;
        }
      } else if (!await isWorthASummary(meetingId!, texts)) {
        console.log('Too few words and no notes, skipping auto-generation');
        setHasCheckedAutoGen(true);
        return;
      }

      // Check what's currently in database
      const currentConfig = await invoke('api_get_model_config') as any;

      // If DB already has a model, use it (never override!)
      if (currentConfig && currentConfig.model) {
        console.log('Using existing model from DB:', currentConfig.model);
        setShouldAutoGenerate(true);
        setHasCheckedAutoGen(true);
        return;
      }

      // DB is empty - check if gemma3:1b exists as fallback
      const hasGemma = await checkForGemmaModel();

      if (hasGemma) {
        console.log('💾 DB empty, using gemma3:1b as initial default');

        await invoke('api_save_model_config', {
          provider: 'ollama',
          model: 'gemma3:1b',
          whisperModel: 'large-v3',
          apiKey: null,
          ollamaEndpoint: null,
        });

        setShouldAutoGenerate(true);
      } else {
        console.log('⚠️ No model configured and gemma3:1b not found');
      }
    } catch (error) {
      console.error('❌ Failed to setup auto-generation:', error);
    }

    setHasCheckedAutoGen(true);
  }, [hasCheckedAutoGen, checkForGemmaModel, source, isAutoSummary, rewritesContinued, meetingId, speakerQueue, canRewrite]);

  // Show the transcript with speakers when it is ready
  const waitedMeetingRef = useRef<string | null>(null);
  /** The text on the page is the one from before */
  const [isTextOld, setIsTextOld] = useState(false);
  useEffect(() => {
    if (waitsForSpeakers) {
      waitedMeetingRef.current = meetingId;
      setIsTextOld(true);
      return;
    }
    const isReady = waitedMeetingRef.current !== null && waitedMeetingRef.current === meetingId;
    waitedMeetingRef.current = null;
    if (isReady) void refetch().finally(() => setIsTextOld(false));
    else setIsTextOld(false);
  }, [waitsForSpeakers, meetingId, refetch]);

  // Sync meeting metadata from pagination hook to meeting details state
  useEffect(() => {
    if (isLoadingTranscripts || transcriptError || !meetingId || meetingId === 'intro-call' || metadata?.id !== meetingId) {
      // Keep the current view until the selected meeting's first transcript page is ready.
      return;
    }

    if (metadata) {
      // Build meeting details from metadata and paginated transcripts
      setMeetingDetails({
        id: metadata.id,
        title: metadata.title,
        created_at: metadata.created_at,
        updated_at: metadata.updated_at,
        transcripts: transcripts, // Paginated transcripts from hook
        folder_path: metadata.folder_path, // For retranscription feature
        program: metadata.program,
      });

      // Sync with sidebar context
      setCurrentMeeting({ id: metadata.id, title: metadata.title });
    }
  }, [metadata, transcripts, meetingId, isLoadingTranscripts, transcriptError, setCurrentMeeting]);

  // Handle transcript loading errors
  useEffect(() => {
    if (transcriptError) {
      console.error('Error loading transcripts:', transcriptError);
      setError(transcriptError);
    }
  }, [transcriptError]);

  // Extract fetchMeetingDetails for use in child components (now refetches via hook)
  const fetchMeetingDetails = useCallback(async () => {
    if (!meetingId || meetingId === 'intro-call') {
      return;
    }

    // The usePaginatedTranscripts hook automatically refetches when meetingId changes
    // This function is kept for compatibility with onMeetingUpdated callback
    console.log('fetchMeetingDetails called - pagination hook will handle refetch');
  }, [meetingId]);

  // Reset states when meetingId changes (prevent race conditions)
  useEffect(() => {
    setMeetingDetails(null);
    setMeetingSummary(null);
    setSummaryResponse(null);
    setError(null);
    setIsLoading(true);
    // Reset auto-generation state to allow new meeting to be checked
    setHasCheckedAutoGen(false);
    setShouldAutoGenerate(false);
    setTaskLine({ id: null, times: 0 });
  }, [meetingId]);

  const openIdRef = useRef(meetingId);
  openIdRef.current = meetingId;
  const readSummary = useCallback(async () => {
    try {
      const response = await invoke<SummaryProcessResponse>('api_get_summary', { meetingId });
      if (openIdRef.current !== meetingId) return;
      setSummaryResponse(response);
      setMeetingSummary(response.status === 'idle' ? null : parseSummaryContent(response.data));
    } catch (error) {
      console.error('Could not read the summary:', error);
    }
  }, [meetingId]);

  useEffect(() => {
    console.log('MeetingDetails useEffect triggered - meetingId:', meetingId);

    if (!meetingId || meetingId === 'intro-call') {
      console.warn('No valid meeting ID in URL - meetingId:', meetingId);
      setError("No meeting selected");
      setIsLoading(false);
      return;
    }

    console.log('Valid meeting ID found, fetching details for:', meetingId);

    setMeetingDetails(null);
    setMeetingSummary(null);
    setSummaryResponse(null);
    setError(null);
    setIsLoading(true);

    let cancelled = false;
    void readSummary().then(() => { if (!cancelled) setIsLoading(false); });
    return () => { cancelled = true; };
  }, [meetingId, readSummary]);

  // Only auto-generate if:
  // 1. We have meeting details
  // 2. No summary exists, or it is out of date
  // 3. Haven't checked yet
  // 4. The speakers are known, if they are to be identified, and the text is the last one
  const isCheckDue = !waitsForSpeakers &&
    !isTextOld &&
    !isLoadingTranscripts &&
    meetingDetails !== null &&
    !isLoading &&
    ((summaryResponse?.status === 'idle' && meetingSummary === null) || canRewrite) &&
    !hasCheckedAutoGen;

  // Auto-generation check: runs when meeting is loaded with no summary, or with one of its first part only
  useEffect(() => {
    const checkAutoGen = async () => {
      if (isCheckDue) {
        console.log('No summary of the whole meeting found, checking for auto-generation...');
        await setupAutoGeneration(transcripts.map(({ text }) => text));
      }
    };

    checkAutoGen();
  }, [isCheckDue, meetingDetails, transcripts, meetingSummary, summaryResponse, setupAutoGeneration]);

  // An open meeting stays, because it can hold unsaved edits: the transcript shows the error itself
  const isBroken = error !== null && !meetingDetails;

  // The light waits for the end of all this, see lib/meetingStage.ts. An error is an end too
  const { report } = useMeetingStage();
  const [summaryWork, setSummaryWork] = useState(NO_SUMMARY_WORK);
  const isLoaded = meetingDetails?.id === meetingId;
  // For a moment it is still about the meeting before
  const { isStarting, isSummarizing, isAsked, hasFailed } = isLoaded ? summaryWork : NO_SUMMARY_WORK;
  const isPreparing = !isBroken && (
    isLoading || !isLoaded || waitsForSpeakers || isTextOld || isCheckDue || shouldAutoGenerate || isStarting
  );
  const isFromRecording = source === 'recording';
  useEffect(() => {
    report(meetingId ? { meetingId, isFromRecording, isPreparing, isSummarizing, isAsked, hasFailed, isBroken } : null);
  }, [report, meetingId, isFromRecording, isPreparing, isSummarizing, isAsked, hasFailed, isBroken]);
  useEffect(() => () => report(null), [report]);
  // Otherwise nobody would write the summary of a new meeting
  useUnfinished('meeting', isPreparing);

  if (isBroken) {
    return (
      <EmptyPage goesBack={goesBack}>
        <AlertCircle aria-hidden="true" strokeWidth={1.5} className="mb-3 size-8 text-ink-faint" />
        <p role="alert" className="text-sm font-medium text-ink">{error}</p>
        <div className="mt-4 flex gap-2">
          {transcriptError && (
            <Button
              onClick={() => {
                setError(null);
                void refetch();
              }}
            >
              Try again
            </Button>
          )}
          <Button asChild variant="secondary"><Link href="/meetings">Back to meetings</Link></Button>
        </div>
      </EmptyPage>
    );
  }

  // Show loading spinner while initial data loads
  if (isLoading || !meetingDetails || meetingDetails.id !== meetingId) {
    return <LoadingPage goesBack={goesBack} />;
  }

  return <PageContent
    key={meetingId}
    initialSummary={summaryResponse}
    onReadSummary={readSummary}
    meeting={meetingDetails}
    summaryData={meetingSummary}
    shouldAutoGenerate={shouldAutoGenerate}
    onAutoGenerateComplete={() => setShouldAutoGenerate(false)}
    onSummaryWork={setSummaryWork}
    onMeetingUpdated={async () => {
      // Refetch meeting details to get updated title from backend
      await fetchMeetingDetails();
      // Refetch meetings list to update sidebar
      await refetchMeetings();
    }}
    onRefetchTranscripts={refetch}
    // Pagination props for efficient transcript loading
    segments={segments}
    isLoadingTranscripts={isLoadingTranscripts}
    transcriptError={transcriptError}
    hasMore={hasMore}
    isLoadingMore={isLoadingMore}
    loadMoreFailed={loadMoreFailed}
    totalCount={totalCount}
    loadedCount={loadedCount}
    onLoadMore={loadMore}
    shownId={lineId}
    shownTimes={taskLine.times}
    onShowLine={(id) => setTaskLine(({ times }) => ({ id, times: times + 1 }))}
    goesBack={goesBack}
  />;
}

/** Loads everything about an open meeting again when it has got a new part, see useRecordingStop */
function Reloading() {
  const source = useSearchParams().get('source');
  const [revision, setRevision] = useState(0);
  useEffect(() => {
    const reload = () => setRevision((count) => count + 1);
    window.addEventListener('meeting-continued', reload);
    return () => window.removeEventListener('meeting-continued', reload);
  }, []);
  return <MeetingDetailsContent key={`${source} ${revision}`} />;
}

export default function MeetingDetails() {
  return (
    <Suspense fallback={<LoadingPage />}>
      <Reloading />
    </Suspense>
  );
}
