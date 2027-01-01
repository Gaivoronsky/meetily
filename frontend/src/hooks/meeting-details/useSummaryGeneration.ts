import { useState, useCallback, useRef, useEffect } from 'react';
import {
  CancelSummaryResponse,
  MeetingSummary,
  ProcessTranscriptResponse,
  SummaryProcessResponse,
  Transcript,
} from '@/types';
import { ModelConfig } from '@/components/ModelSettingsModal';
import { useSidebar } from '@/components/Sidebar/SidebarProvider';
import { invoke as invokeTauri } from '@tauri-apps/api/core';
import { speakersOf, transcriptLine } from '@/lib/speakers';
import { toast } from 'sonner';

import {
  detectAndCacheSummaryLanguage,
  readMeetingSummaryLanguage,
  readCachedDetectedSummaryLanguage,
} from '@/lib/summary-language-preferences';
import { asSentence } from '@/lib/messages';
import { parseSummaryContent, readSummaryMetadata } from '@/lib/summary-content';
import { errorText } from '@/lib/utils';

async function resolveSummaryLanguage(
  meetingId: string,
  transcriptTexts: string[]
): Promise<string | null> {
  try {
    const perMeeting = await readMeetingSummaryLanguage(meetingId);
    if (perMeeting.language) return perMeeting.language;
  } catch (err) {
    console.warn('Failed to load meeting summary language:', err);
    toast.warning('Could not load the language of the summary', {
      description: 'This one will be in the main language of the meeting.',
      duration: 8000,
    });
  }

  try {
    const cachedDetected = await readCachedDetectedSummaryLanguage(meetingId);
    if (cachedDetected) return cachedDetected;
  } catch (err) {
    console.warn('Failed to load cached detected summary language:', err);
  }

  try {
    const detection = await detectAndCacheSummaryLanguage(meetingId, transcriptTexts);
    if (detection.reason === 'tie') {
      toast.warning('This meeting has two languages', {
        description: 'If the summary is in the wrong one, choose the other one above it.',
        duration: 8000,
      });
    }
    return detection.language;
  } catch (err) {
    console.warn('Failed to detect transcript summary language:', err);
    return null;
  }
}

const NO_REASON = 'The model has not said why.';

type SummaryStatus = 'idle' | 'processing' | 'summarizing' | 'regenerating' | 'completed' | 'error';

function restoredSummaryStatus(response?: SummaryProcessResponse | null): SummaryStatus {
  if (!response) return 'idle';
  if (response.status === 'pending' || response.status === 'processing') return 'processing';
  if (response.status === 'error' || response.status === 'failed') return 'error';
  if (parseSummaryContent(response.data)) return 'completed';
  if (response.status === 'completed') return 'error';
  return 'idle';
}

interface UseSummaryGenerationProps {
  initialSummary?: SummaryProcessResponse | null;
  meeting: {
    id: string;
  };
  transcripts: Transcript[];
  modelConfig: ModelConfig;
  isModelConfigLoading: boolean;
  selectedTemplate: string;
  onMeetingUpdated?: () => Promise<void>;
  updateMeetingTitle: (title: string) => void;
  setAiSummary: (summary: MeetingSummary | null) => void;
  /** For a model that cannot be used. Missing if the page shows a way to the settings itself */
  onOpenModelSettings?: () => void;
  /** Its panel is open, or opens as soon as it has something to show. Otherwise the end is told in a message */
  isSummaryShown?: boolean;
  /** The page is below the light, and can come out of it with the summary. What there is to tell waits for `tellEnd` */
  isVeiled?: boolean;
  onShowSummary?: () => void;
}

export function useSummaryGeneration({
  initialSummary,
  meeting,
  transcripts,
  modelConfig,
  isModelConfigLoading,
  selectedTemplate,
  onMeetingUpdated,
  updateMeetingTitle,
  setAiSummary,
  onOpenModelSettings,
  isSummaryShown = false,
  isVeiled = false,
  onShowSummary,
}: UseSummaryGenerationProps) {
  const restored = initialSummary?.meeting_id === meeting.id ? initialSummary : null;
  const [summaryStatus, setSummaryStatus] = useState<SummaryStatus>(() => restoredSummaryStatus(restored));
  const [summaryError, setSummaryError] = useState<string | null>(() =>
    restoredSummaryStatus(restored) === 'error'
      ? restored?.error || NO_REASON
      : null,
  );
  /** The text and the model are looked at, before the summary has a status */
  const [isStarting, setIsStarting] = useState(false);
  /** The meeting was continued after the summary was written */
  const [isFirstPartOnly, setIsFirstPartOnly] = useState(!!restored?.first_part_only);
  // A ref, because the polling keeps the callbacks from when it started
  const isSummaryShownRef = useRef(isSummaryShown);
  isSummaryShownRef.current = isSummaryShown;
  const isVeiledRef = useRef(isVeiled);
  isVeiledRef.current = isVeiled;
  const showSummaryRef = useRef(onShowSummary);
  showSummaryRef.current = onShowSummary;
  /** Its button is only for this page */
  const messageRef = useRef<string | number | null>(null);
  /** Shows the message about the end, once */
  const untoldRef = useRef<((isShown: boolean) => void) | null>(null);
  const tellEnd = useCallback((isShown: boolean) => {
    untoldRef.current?.(isShown);
    untoldRef.current = null;
  }, []);
  const mountedRef = useRef(true);
  const visibleMeetingIdRef = useRef(meeting.id);
  visibleMeetingIdRef.current = meeting.id;
  const generationIdRef = useRef(0);
  const activeProcessIdRef = useRef<string | null>(null);
  const { startSummaryPolling, stopSummaryPolling } = useSidebar();

  const failGeneration = useCallback((
    generationId: number,
    isRegeneration: boolean,
    message: string,
  ) => {
    if (!mountedRef.current || visibleMeetingIdRef.current !== meeting.id || generationId !== generationIdRef.current) {
      return;
    }
    activeProcessIdRef.current = null;
    setSummaryError(message);
    setSummaryStatus('error');
    if (!isSummaryShownRef.current) {
      toast.error(`Could not write the summary${isRegeneration ? ' again' : ''}`, { description: message, duration: 15_000 });
    }
  }, [meeting.id]);

  const handlePollingResult = useCallback(async (
    pollingResult: SummaryProcessResponse,
    generationId: number,
    isRegeneration: boolean,
  ) => {
    if (!mountedRef.current || visibleMeetingIdRef.current !== meeting.id || generationId !== generationIdRef.current) {
      return;
    }
    if (pollingResult.status === 'cancelled') {
      let existing: SummaryProcessResponse;
      try {
        existing = await invokeTauri<SummaryProcessResponse>('api_get_summary', {
          meetingId: meeting.id,
        });
      } catch (error) {
        console.error('Failed to reload summary after cancellation:', error);
        failGeneration(generationId, isRegeneration,
          'It was stopped, but the old summary could not be loaded. Open the meeting again.');
        return;
      }
      if (!mountedRef.current || visibleMeetingIdRef.current !== meeting.id || generationId !== generationIdRef.current) {
        return;
      }
      const restoredSummary = parseSummaryContent(existing.data);
      setAiSummary(restoredSummary);
      setSummaryStatus(restoredSummary ? 'completed' : 'idle');
      setSummaryError(null);
      activeProcessIdRef.current = null;
      return;
    }

    if (pollingResult.status === 'error' || pollingResult.status === 'failed') {
      const errorMessage = pollingResult.error || NO_REASON;
      if (isRegeneration) {
        let existing: SummaryProcessResponse;
        try {
          existing = await invokeTauri<SummaryProcessResponse>('api_get_summary', {
            meetingId: meeting.id,
          });
        } catch (error) {
          console.error('Failed to reload previous summary after generation failure:', error);
          failGeneration(generationId, isRegeneration,
            `${asSentence(errorMessage)} The old summary could not be loaded. Open the meeting again.`);
          return;
        }
        if (!mountedRef.current || visibleMeetingIdRef.current !== meeting.id || generationId !== generationIdRef.current) {
          return;
        }
        const restoredSummary = parseSummaryContent(existing.data);
        if (restoredSummary) {
          setAiSummary(restoredSummary);
          setSummaryStatus('completed');
          setSummaryError(null);
          toast.error('Could not write the summary again', {
            description: `${asSentence(errorMessage)} The old one is still there.`,
            duration: 15_000,
          });
          activeProcessIdRef.current = null;
          return;
        }
      }
      failGeneration(generationId, isRegeneration, errorMessage);
      return;
    }

    if (pollingResult.status === 'completed') {
      const summary = parseSummaryContent(pollingResult.data);
      if (!summary) {
        failGeneration(generationId, isRegeneration,
          'The model has not written anything. Try again.',
        );
        return;
      }
      const metadata = readSummaryMetadata(pollingResult.data);
      const meetingName = metadata.meetingName || pollingResult.meetingName;
      if (meetingName) {
        updateMeetingTitle(meetingName);
      }
      setAiSummary(summary);
      setSummaryStatus('completed');
      // Still, if the meeting was continued while it was written
      setIsFirstPartOnly(!!pollingResult.first_part_only);
      activeProcessIdRef.current = null;
      setSummaryError(null);
      untoldRef.current = (isShown) => {
        const way = isShown ? {} : { action: { label: 'Show', onClick: () => showSummaryRef.current?.() } };
        if (metadata.normalizationFallback) {
          messageRef.current = toast.warning('A part of the summary may not be in English', {
            description: 'Write it again if you want all of it in English.', duration: 10_000, ...way,
          });
        } else if (metadata.reasoningStripped) {
          messageRef.current = toast.info('The reasoning of the model was removed from the summary', way);
        } else if (way.action) {
          messageRef.current = toast.success('The summary is ready', way);
        }
      };
      if (!isVeiledRef.current) tellEnd(isSummaryShownRef.current);
      if (meetingName && onMeetingUpdated) {
        await onMeetingUpdated();
      }
    }
  }, [failGeneration, meeting.id, onMeetingUpdated, setAiSummary, tellEnd, updateMeetingTitle]);

  // Keep polling attached across ordinary rerenders without retaining stale view callbacks.
  const pollingResultRef = useRef(handlePollingResult);
  pollingResultRef.current = handlePollingResult;

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      if (messageRef.current !== null) toast.dismiss(messageRef.current);
      if (activeProcessIdRef.current) {
        stopSummaryPolling(meeting.id, activeProcessIdRef.current);
      }
    };
  }, [meeting.id, stopSummaryPolling]);

  useEffect(() => {
    if (!initialSummary || initialSummary.meeting_id !== meeting.id) return;
    const status = restoredSummaryStatus(initialSummary);
    setIsFirstPartOnly(!!initialSummary.first_part_only);
    setSummaryStatus(status);
    setSummaryError(status === 'error'
      ? initialSummary.error || NO_REASON
      : null);
    if (status !== 'processing' || !initialSummary.start) return;

    const generationId = ++generationIdRef.current;
    activeProcessIdRef.current = initialSummary.start;
    const isRegeneration = !!parseSummaryContent(initialSummary.data);
    startSummaryPolling(meeting.id, initialSummary.start, result =>
      pollingResultRef.current(result, generationId, isRegeneration));
  }, [initialSummary, meeting.id, startSummaryPolling]);

  const processSummary = useCallback(async ({
    transcriptText,
    transcriptTexts,
    customPrompt = '',
    isRegeneration = false,
    keepsTitle = false,
  }: {
    /** Empty if there are only notes, which the backend knows */
    transcriptText: string;
    /** For the language */
    transcriptTexts?: string[];
    customPrompt?: string;
    isRegeneration?: boolean;
    keepsTitle?: boolean;
  }) => {
    const generationId = ++generationIdRef.current;
    activeProcessIdRef.current = null;
    setSummaryStatus(isRegeneration ? 'regenerating' : 'processing');
    setSummaryError(null);

    try {
      if (![transcriptText, ...transcriptTexts ?? []].some((text) => text.trim())) {
        failGeneration(generationId, isRegeneration, 'There is no text to summarize.');
        return;
      }

      const summaryLanguage = await resolveSummaryLanguage(
        meeting.id,
        transcriptTexts?.length ? transcriptTexts : [transcriptText],
      );
      if (!mountedRef.current || visibleMeetingIdRef.current !== meeting.id || generationId !== generationIdRef.current) {
        return;
      }

      const result = await invokeTauri<ProcessTranscriptResponse>('api_process_transcript', {
        text: transcriptText,
        model: modelConfig.provider,
        modelName: modelConfig.model,
        meetingId: meeting.id,
        chunkSize: 40000,
        overlap: 1000,
        customPrompt,
        templateId: selectedTemplate,
        summaryLanguage,
        keepTitle: keepsTitle,
      });
      const processId = result.process_id;
      if (!mountedRef.current || visibleMeetingIdRef.current !== meeting.id) return;
      if (generationId !== generationIdRef.current) {
        await invokeTauri('api_cancel_summary', { meetingId: meeting.id, processId }).catch(() => {});
        return;
      }
      activeProcessIdRef.current = processId;

      startSummaryPolling(meeting.id, processId, result =>
        pollingResultRef.current(result, generationId, isRegeneration));
    } catch (error) {
      failGeneration(generationId, isRegeneration, errorText(error));
    }
  }, [
    failGeneration,
    meeting.id,
    modelConfig,
    onMeetingUpdated,
    selectedTemplate,
    setAiSummary,
    startSummaryPolling,
    updateMeetingTitle,
  ]);

  // Helper function to fetch ALL transcripts for summary generation. Null if that fails: it is not a meeting without one
  const fetchAllTranscripts = useCallback(async (meetingId: string): Promise<Transcript[] | null> => {
    try {
      console.log('📊 Fetching all transcripts for meeting:', meetingId);

      // First, get total count by fetching first page
      const firstPage = await invokeTauri('api_get_meeting_transcripts', {
        meetingId,
        limit: 1,
        offset: 0,
      }) as { transcripts: Transcript[]; total_count: number; has_more: boolean };

      const totalCount = firstPage.total_count;
      console.log(`📊 Total transcripts in database: ${totalCount}`);

      if (totalCount === 0) {
        return [];
      }

      // Fetch all transcripts in one call
      const allData = await invokeTauri('api_get_meeting_transcripts', {
        meetingId,
        limit: totalCount,
        offset: 0,
      }) as { transcripts: Transcript[]; total_count: number; has_more: boolean };

      console.log(`✅ Fetched ${allData.transcripts.length} transcripts from database`);
      return allData.transcripts;
    } catch (error) {
      console.error('❌ Error fetching all transcripts:', error);
      return null;
    }
  }, []);

  const buildSummaryTranscriptPayload = useCallback(async (allTranscripts: Transcript[]) => {
    const speakers = await speakersOf(meeting.id, allTranscripts);
    return {
      transcriptText: allTranscripts
        .map((transcript) => transcriptLine(transcript, speakers))
        .join('\n'),
      transcriptTexts: allTranscripts.map((transcript) => transcript.text),
    };
  }, [meeting.id]);

  /** The summary shows it itself, unless the settings open over it */
  const showPreflightError = useCallback((message: string, isCovered = false) => {
    setSummaryError(message);
    setSummaryStatus('error');
    if (isCovered || !isSummaryShownRef.current) toast.error('Could not write the summary', { description: message, duration: 10_000 });
  }, []);

  /** What the summary is written from. Null if that cannot be: `fail` says why */
  const prepareSummary = useCallback(async (fail: typeof showPreflightError) => {
    const askForModel = (message: string) => {
      fail(message, !!onOpenModelSettings);
      onOpenModelSettings?.();
    };
    const allTranscripts = await fetchAllTranscripts(meeting.id);
    if (!allTranscripts) {
      fail('The transcript could not be loaded.');
      return null;
    }
    let notes = '';
    if (!allTranscripts.length) {
      notes = await invokeTauri<string>('get_meeting_notes', { meetingId: meeting.id }).catch(() => '');
      if (!notes.trim()) {
        fail('There is no transcript and there are no notes to summarize.');
        return null;
      }
    }

    try {
      if (modelConfig.provider === 'ollama') {
        const models = await invokeTauri<unknown[]>('get_ollama_models', {
          endpoint: modelConfig.ollamaEndpoint || null,
        });
        if (models.length === 0) {
          fail('Ollama has no models. Download one in Settings > Summary.');
          return null;
        }
      }
      if (modelConfig.provider === 'builtin-ai') {
        if (!modelConfig.model) {
          askForModel('Choose a model first.');
          return null;
        }
        const isReady = await invokeTauri<boolean>('builtin_ai_is_model_ready', {
          modelName: modelConfig.model,
          refresh: true,
        });
        if (!isReady) {
          askForModel('The chosen model cannot be used. Download it, or choose another one.');
          return null;
        }
      }
    } catch (error) {
      console.error('Failed to validate summary model:', error);
      fail(`${asSentence(errorText(error))} You can choose another model in Settings > Summary.`);
      return null;
    }

    return notes ? { transcriptText: '', transcriptTexts: [notes] } : buildSummaryTranscriptPayload(allTranscripts);
  }, [buildSummaryTranscriptPayload, fetchAllTranscripts, meeting.id, modelConfig, onOpenModelSettings]);

  /**
   * With `keepsTitle` the summary does not rename the meeting. `isWanted` is asked again when the model was checked,
   * which can take a while. From then on the old summary cannot be edited.
   */
  const handleGenerateSummary = useCallback(async (customPrompt: string = '', keepsTitle = false, isWanted: () => boolean = () => true) => {
    if (isModelConfigLoading) {
      toast.info('The model settings are still loading', { description: 'Try again in a moment.' });
      return;
    }
    const startId = ++generationIdRef.current;
    /** Not if it was stopped meanwhile */
    const isGoingOn = () => startId === generationIdRef.current;
    setIsStarting(true);
    const source = await prepareSummary((...told) => { if (isGoingOn()) showPreflightError(...told); });
    if (!isGoingOn()) return;
    setIsStarting(false);
    if (source && isWanted()) await processSummary({ ...source, customPrompt, keepsTitle });
  }, [isModelConfigLoading, prepareSummary, processSummary, showPreflightError]);

  // Public API: Regenerate summary from the current saved transcript
  const handleRegenerateSummary = useCallback(async () => {
    const allTranscripts = await fetchAllTranscripts(meeting.id);

    if (!allTranscripts?.length) {
      console.error('No transcripts available for regeneration');
      toast.error('There is no transcript to summarize');
      return;
    }

    await processSummary({
      ...await buildSummaryTranscriptPayload(allTranscripts),
      isRegeneration: true
    });
  }, [meeting.id, fetchAllTranscripts, buildSummaryTranscriptPayload, processSummary]);

  // Public API: Stop ongoing summary generation
  const handleStopGeneration = useCallback(async () => {
    const generationId = generationIdRef.current;
    const processId = activeProcessIdRef.current;
    if (!processId) {
      generationIdRef.current += 1;
      activeProcessIdRef.current = null;
      setIsStarting(false);
      setSummaryStatus('idle');
      setSummaryError(null);
      return;
    }

    try {
      const result = await invokeTauri<CancelSummaryResponse>('api_cancel_summary', {
        meetingId: meeting.id,
        processId,
      });
      if (!mountedRef.current || visibleMeetingIdRef.current !== meeting.id || generationId !== generationIdRef.current) {
        return;
      }
      if (result.cancelled) {
        generationIdRef.current += 1;
        activeProcessIdRef.current = null;
        stopSummaryPolling(meeting.id, processId);
        setSummaryStatus('idle');
        setSummaryError(null);
      } else if (activeProcessIdRef.current === processId) {
        toast.info('The summary cannot be stopped any more', { description: 'It is almost ready.' });
      }
    } catch (error) {
      console.error('Failed to cancel summary generation:', error);
      if (
        generationId === generationIdRef.current
        && activeProcessIdRef.current === processId
      ) {
        toast.error('Could not stop the summary', { description: 'It is still being written.' });
      }
    }
  }, [meeting.id, stopSummaryPolling]);

  return {
    summaryStatus,
    summaryError,
    isStarting,
    isFirstPartOnly,
    handleGenerateSummary,
    handleRegenerateSummary,
    handleStopGeneration,
    tellEnd,
  };
}
