"use client";
import { useCallback, useState, useEffect, useLayoutEffect, useMemo, useRef } from 'react';
import { Copy, FileText, ListChecks, Loader2, NotebookPen, type LucideIcon } from 'lucide-react';
import { MeetingSummary, SummaryProcessResponse, TranscriptSegmentData } from '@/types';
import { Button } from '@/components/ui/button';
import { invoke } from '@tauri-apps/api/core';
import { toast } from 'sonner';
import { errorText } from '@/lib/utils';
import { claudeModelName } from '@/components/ClaudeCodeStatus';
import { DiscussInClaude } from '@/components/MeetingDetails/DiscussInClaude';
import { MeetingActions } from '@/components/MeetingDetails/MeetingActions';
import { MeetingHeader } from '@/components/MeetingDetails/MeetingHeader';
import { MeetingPlayer } from '@/components/MeetingDetails/MeetingPlayer';
import { TranscriptPanel } from '@/components/MeetingDetails/TranscriptPanel';
import { SummaryToolbar } from '@/components/MeetingDetails/SummaryToolbar';
import { SummaryPanel } from '@/components/MeetingDetails/SummaryPanel';
import { NotesPanel } from '@/components/MeetingDetails/NotesPanel';
import { TasksPanel, TasksToolbar } from '@/components/MeetingDetails/TasksPanel';
import { MeetingDetailsSplitView, WIDE_PAGE, type MeetingSide } from '@/components/MeetingDetails/MeetingDetailsSplitView';
import type { SummaryBasis } from '@/components/EmptyStateSummary';
import { ModelConfig } from '@/components/ModelSettingsModal';
import { NO_SUMMARY_WORK, type SummaryWork } from '@/lib/meetingStage';
import { hasTypedTitle } from '@/lib/recordingTitle';
import { hasVisibleSummaryContent, parseSummaryContent } from '@/lib/summary-content';
import { isTooShort } from '@/lib/summaryInput';

// Custom hooks
import { useMeetingData } from '@/hooks/meeting-details/useMeetingData';
import { useSummaryGeneration } from '@/hooks/meeting-details/useSummaryGeneration';
import { useTemplates } from '@/hooks/meeting-details/useTemplates';
import { useCopyOperations } from '@/hooks/meeting-details/useCopyOperations';
import { useMeetingOperations } from '@/hooks/meeting-details/useMeetingOperations';
import { lineAt, useMeetingSound } from '@/hooks/meeting-details/useMeetingSound';
import { useMeetingSpeakers } from '@/hooks/useMeetingSpeakers';
import { useConfig } from '@/contexts/ConfigContext';
import { useMeetingStage } from '@/contexts/MeetingStageContext';
import { useMeetingTasks } from '@/contexts/TasksContext';

const SIDES: Array<{ id: MeetingSide; label: string; icon: LucideIcon }> = [
  { id: 'summary', label: 'Summary', icon: FileText },
  { id: 'notes', label: 'Notes', icon: NotebookPen },
  { id: 'tasks', label: 'Tasks', icon: ListChecks },
];

export default function PageContent({
  meeting,
  summaryData,
  initialSummary,
  shouldAutoGenerate = false,
  onAutoGenerateComplete,
  onSummaryWork,
  onMeetingUpdated,
  onRefetchTranscripts,
  // Pagination props for efficient transcript loading
  segments,
  isLoadingTranscripts,
  transcriptError,
  hasMore,
  isLoadingMore,
  loadMoreFailed,
  totalCount,
  loadedCount,
  onLoadMore,
  shownId,
  shownTimes,
  onShowLine,
  goesBack = false,
}: {
  meeting: any;
  summaryData: MeetingSummary | null;
  initialSummary: SummaryProcessResponse | null;
  shouldAutoGenerate?: boolean;
  onAutoGenerateComplete?: () => void;
  /** For the light, which goes on until the summary is written */
  onSummaryWork?: (work: SummaryWork) => void;
  onMeetingUpdated?: () => Promise<void>;
  onRefetchTranscripts: () => Promise<void>;
  // Pagination props
  segments: TranscriptSegmentData[];
  isLoadingTranscripts: boolean;
  transcriptError: string | null;
  hasMore: boolean;
  isLoadingMore: boolean;
  loadMoreFailed: boolean;
  totalCount: number;
  loadedCount: number;
  onLoadMore: () => void;
  /** The line of the transcript that the address leads to, or a task that was clicked */
  shownId: string | null;
  /** Another number each time a task was clicked */
  shownTimes?: number;
  onShowLine: (lineId: string) => void;
  /** For the way back, see `BackButton` */
  goesBack?: boolean;
}) {
  // State
  const [customPrompt, setCustomPrompt] = useState<string>('');
  const [notes, setNotes] = useState('');
  // Every meeting begins with its transcript alone, except one that comes out of the light with a new summary
  const [side, setSide] = useState<MeetingSide | null>(null);
  const sideButtons = useRef<Partial<Record<MeetingSide, HTMLButtonElement | null>>>({});
  const closeSide = () => {
    // The cross goes away with the side, and the focus would go with it
    if (side) sideButtons.current[side]?.focus();
    setSide(null);
  };

  // Ref to store the modal open function from SummaryToolbar
  const openModelSettingsRef = useRef<(() => void) | null>(null);
  const autoGenerationStartedMeetingIdRef = useRef<string | null>(null);

  const pageRef = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(0);
  useLayoutEffect(() => {
    const page = pageRef.current;
    if (!page) return;
    const measure = () => setWidth(page.clientWidth);
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(page);
    return () => observer.disconnect();
  }, []);

  // Get model config from ConfigContext
  const { modelConfig, setModelConfig, isModelConfigLoading } = useConfig();

  // Claude model for the summaries of this meeting until the page is left; the default stays.
  const [claudeModel, setClaudeModel] = useState<string | null>(null);
  const summaryModelConfig = useMemo<ModelConfig>(
    () => claudeModel ? { ...modelConfig, provider: 'claude-code', model: claudeModel } : modelConfig,
    [claudeModel, modelConfig],
  );

  // Custom hooks
  const meetingData = useMeetingData({ meeting, summaryData, onMeetingUpdated });
  // A summary that is written again for a continued meeting keeps its form
  const templates = useTemplates(initialSummary?.first_part_only?.template_id);
  const hasSummary = hasVisibleSummaryContent(meetingData.aiSummary);
  const {
    speakers, people, answers, areAnswersLoading, isFull, name: nameSpeaker, renamePerson, merge, answerVoice, rememberVoice,
  } = useMeetingSpeakers(meeting.id, segments, onRefetchTranscripts, hasSummary);

  // Callback to register the modal open function
  const handleRegisterModalOpen = useCallback((openFn: () => void) => {
    openModelSettingsRef.current = openFn;
  }, []);

  // Callback to trigger modal open (called from error handler)
  const handleOpenModelSettings = useCallback(() => {
    openModelSettingsRef.current?.();
  }, []);

  // Save model config to backend database and sync via event
  const handleSaveModelConfig = async (config?: ModelConfig) => {
    if (!config) return;
    try {
      await invoke('api_save_model_config', {
        provider: config.provider,
        model: config.model,
        whisperModel: config.whisperModel,
        apiKey: config.apiKey ?? null,
        ollamaEndpoint: config.ollamaEndpoint ?? null,
      });

      // Emit event so ConfigContext and other listeners stay in sync
      const { emit } = await import('@tauri-apps/api/event');
      await emit('model-config-updated', config);
      setClaudeModel(null);
    } catch (error) {
      console.error('Failed to save model config:', error);
      toast.error('Could not save the model settings', { description: errorText(error), duration: 10_000 });
    }
  };

  const { veil, takeSummaryShown } = useMeetingStage();
  const isVeiled = veil !== null;
  const summaryGeneration = useSummaryGeneration({
    initialSummary,
    meeting,
    transcripts: meetingData.transcripts,
    modelConfig: summaryModelConfig,
    isModelConfigLoading,
    selectedTemplate: templates.selectedTemplate,
    onMeetingUpdated,
    updateMeetingTitle: meetingData.updateMeetingTitle,
    setAiSummary: meetingData.setAiSummary,
    onOpenModelSettings: handleOpenModelSettings,
    isSummaryShown: side === 'summary',
    isVeiled,
    onShowSummary: () => setSide('summary'),
  });

  const copyOperations = useCopyOperations({
    meeting,
    transcripts: meetingData.transcripts,
    meetingTitle: meetingData.meetingTitle,
    aiSummary: meetingData.aiSummary,
    blockNoteSummaryRef: meetingData.blockNoteSummaryRef,
  });

  const meetingOperations = useMeetingOperations({
    meeting,
  });

  const sound = useMeetingSound(meeting.id);
  const [playedFrom, setPlayedFrom] = useState<{ second: number } | null>(null);
  const playFrom = useCallback((second: number) => setPlayedFrom({ second }), []);
  /** The line of the transcript that is heard */
  const [heardId, setHeardId] = useState<string | null>(null);
  useEffect(() => {
    if (sound) return;
    // Otherwise the player would play it again when it comes back, for example after the meeting was continued
    setPlayedFrom(null);
    setHeardId(null);
  }, [sound]);

  const { summaryStatus, summaryError, isFirstPartOnly, handleGenerateSummary, tellEnd } = summaryGeneration;
  // Before the page is seen, or it would be there for a moment without the summary
  useLayoutEffect(() => {
    if (isVeiled) return;
    const isNew = takeSummaryShown(meeting.id);
    if (isNew) setSide('summary');
    tellEnd(isNew);
  }, [isVeiled, takeSummaryShown, meeting.id, tellEnd]);

  const isDirtyRef = useRef(false);
  isDirtyRef.current = meetingData.isSummaryDirty;
  const isGenerating = summaryStatus === 'processing' || summaryStatus === 'summarizing' || summaryStatus === 'regenerating';

  const [isStarting, setIsStarting] = useState(false);
  const startSummary = useCallback(async (...args: Parameters<typeof handleGenerateSummary>) => {
    setIsStarting(true);
    try {
      await handleGenerateSummary(...args);
    } finally {
      setIsStarting(false);
    }
  }, [handleGenerateSummary]);
  const hasFailed = !!summaryError;
  useEffect(() => { onSummaryWork?.({ isStarting, isSummarizing: isGenerating, hasFailed }); }, [onSummaryWork, isStarting, isGenerating, hasFailed]);
  useEffect(() => () => onSummaryWork?.(NO_SUMMARY_WORK), [onSummaryWork]);

  // Auto-generate only after the model configuration has settled and the default template is known.
  useEffect(() => {
    if (
      !shouldAutoGenerate
      || (summaryGeneration.summaryStatus !== 'idle' && (!isFirstPartOnly || isGenerating))
      || isModelConfigLoading
      || templates.isLoading
      || autoGenerationStartedMeetingIdRef.current === meeting.id
    ) {
      return;
    }

    autoGenerationStartedMeetingIdRef.current = meeting.id;
    onAutoGenerateComplete?.();
    // The user is changing the old summary: then the page only offers to write it again
    const isWanted = () => !isFirstPartOnly || !isDirtyRef.current;
    if (!isWanted()) return;
    console.log(`🤖 Auto-generating summary with ${modelConfig.provider}/${modelConfig.model}...`);
    void startSummary('', isFirstPartOnly || hasTypedTitle(meeting.id), isWanted);
  }, [
    shouldAutoGenerate,
    meeting.id,
    isFirstPartOnly,
    isGenerating,
    isModelConfigLoading,
    templates.isLoading,
    modelConfig.provider,
    modelConfig.model,
    startSummary,
    summaryGeneration.summaryStatus,
    onAutoGenerateComplete,
  ]);

  const hasNotes = notes.trim() !== '';
  const isShort = useMemo(() => !hasMore && isTooShort(segments.map(({ text }) => text)), [hasMore, segments]);
  const basis: SummaryBasis = meetingData.transcripts.length === 0
    ? hasNotes ? 'notes' : 'nothing'
    : isShort && !hasNotes ? 'few words' : 'transcript';
  const isClaude = summaryModelConfig.provider === 'claude-code';

  /** What the user would not know while the summary is closed */
  const summaryNews = isGenerating ? 'being written'
    : meetingData.isSummaryDirty ? 'unsaved changes'
    : summaryError ? 'could not be written'
    : isFirstPartOnly ? 'about the first part only'
    : null;

  const meetingTasks = useMeetingTasks(meeting.id);
  const openTasks = meetingTasks.found?.tasks.filter(({ state }) => state === 'open').length ?? 0;
  const search = meetingTasks.found?.search.state;
  const isSearching = search === 'running';
  const tasksNews = isSearching ? 'being looked for' : search === 'failed' ? 'could not be looked for' : null;
  /** What looks for tasks: the saved model, also if this meeting has another one for its summaries */
  const tasksProps = {
    ...meetingTasks,
    meetingId: meeting.id,
    canFind: basis !== 'nothing',
    model: modelConfig.provider === 'claude-code' ? claudeModelName(modelConfig.model) : modelConfig.model || null,
  };
  const showLine = (lineId: string) => {
    // It has the place of the transcript there
    if (width < WIDE_PAGE) closeSide();
    onShowLine(lineId);
  };

  const generateSummary = () => {
    void startSummary(customPrompt, hasTypedTitle(meeting.id));
  };

  const rewriteSummary = () => {
    void startSummary(customPrompt, true);
  };

  const copyTranscript = () => {
    void copyOperations.handleCopyTranscript();
  };

  return (
    // What scrolls has room for the player at its end
    <div ref={pageRef} className="flex h-full min-w-0 flex-col" style={sound ? { '--player': '62px' } as React.CSSProperties : undefined}>
      <MeetingHeader
        meeting={meeting}
        title={meetingData.meetingTitle}
        onRename={meetingData.renameMeeting}
        onDragOut={totalCount > 0 ? () => void copyOperations.handleExport('drag_meeting') : undefined}
        speakers={speakers}
        goesBack={goesBack}
      >
        {SIDES.map(({ id, label, icon: Icon }) => {
          const news = side === id ? null : { summary: summaryNews, notes: null, tasks: tasksNews }[id];
          const count = id === 'tasks' ? openTasks : 0;
          const name = [label, count > 0 && `${count} open`, news].filter(Boolean).join(', ');
          const isWorking = { summary: isGenerating, notes: false, tasks: isSearching }[id];
          return (
            <Button
              key={id}
              ref={(element) => { sideButtons.current[id] = element; }}
              variant="glass"
              size={width >= WIDE_PAGE ? 'default' : 'icon'}
              title={side === id ? `Close: ${label}` : name}
              aria-label={name}
              aria-pressed={side === id}
              className="relative aria-pressed:bg-brand-soft aria-pressed:text-brand-ink"
              onClick={() => setSide(side === id ? null : id)}
            >
              {isWorking ? <Loader2 className="animate-spin" /> : <Icon />}
              {width >= WIDE_PAGE && label}
              {width >= WIDE_PAGE && count > 0 && <span className="text-xs tabular-nums opacity-70">{count}</span>}
              {news && !isWorking && <span aria-hidden="true" className="absolute right-0.5 top-0.5 size-1.5 rounded-full bg-warn-ink" />}
            </Button>
          );
        })}
        <DiscussInClaude disabled={totalCount === 0} onDiscuss={copyOperations.handleDiscuss} />
        <MeetingActions
          meetingId={meeting.id}
          title={meetingData.meetingTitle}
          folderPath={meeting.folder_path}
          hasTranscript={totalCount > 0}
          hasSpeakers={speakers.length > 0}
          onCopyTranscript={copyTranscript}
          onExport={copyOperations.handleExport}
          onOpenFolder={meetingOperations.handleOpenMeetingFolder}
          onRefetchTranscripts={onRefetchTranscripts}
        />
      </MeetingHeader>

      <MeetingDetailsSplitView
        width={width}
        side={side}
        onClose={closeSide}
        summaryToolbar={
          <SummaryToolbar
            meetingId={meeting.id}
            canSummarize={basis !== 'nothing'}
            hasSummary={hasSummary}
            isGenerating={isGenerating}
            onGenerate={generateSummary}
            onStop={summaryGeneration.handleStopGeneration}
            context={customPrompt}
            onContextChange={setCustomPrompt}
            templates={templates.availableTemplates}
            selectedTemplate={templates.selectedTemplate}
            onTemplateSelect={templates.handleTemplateSelection}
            modelConfig={modelConfig}
            setModelConfig={setModelConfig}
            onSaveModelConfig={handleSaveModelConfig}
            isModelConfigLoading={isModelConfigLoading}
            claudeModel={claudeModel}
            onClaudeModelChange={setClaudeModel}
            onOpenModelSettings={handleRegisterModalOpen}
            isDirty={meetingData.isSummaryDirty}
            isSaving={meetingData.isSaving}
            onSave={meetingData.saveAllChanges}
            onCopy={copyOperations.handleCopySummary}
            summaryVersion={meetingData.summaryVersion}
            onRestore={(summary) => meetingData.setAiSummary(parseSummaryContent(summary))}
          />
        }
        summary={
          <SummaryPanel
            summary={meetingData.aiSummary}
            summaryVersion={meetingData.summaryVersion}
            summaryRef={meetingData.blockNoteSummaryRef}
            hasSummary={hasSummary}
            isFirstPartOnly={isFirstPartOnly}
            isDirty={meetingData.isSummaryDirty}
            basis={basis}
            hasModel={modelConfig.provider !== null && modelConfig.model !== null}
            isModelLoading={isModelConfigLoading}
            isGenerating={isGenerating}
            isClaude={isClaude}
            error={summaryError}
            context={customPrompt}
            onContextChange={setCustomPrompt}
            onGenerate={generateSummary}
            onRewrite={rewriteSummary}
            onSave={meetingData.handleSaveSummary}
            onChange={meetingData.handleSummaryChange}
            onDirtyChange={meetingData.setIsSummaryDirty}
          />
        }
        notes={<NotesPanel meetingId={meeting.id} onChange={setNotes} />}
        tasksToolbar={<TasksToolbar {...tasksProps} />}
        tasks={<TasksPanel {...tasksProps} isOpen={side === 'tasks'} onShowLine={showLine} />}
        transcriptToolbar={
          <Button
            variant="ghost"
            size="icon"
            title="Copy transcript"
            aria-label="Copy transcript"
            disabled={totalCount === 0}
            onClick={copyTranscript}
          >
            <Copy />
          </Button>
        }
        transcript={
          <TranscriptPanel
            meetingId={meeting.id}
            title={meetingData.meetingTitle}
            folderPath={meeting.folder_path}
            isShort={isShort}
            segments={segments}
            speakers={speakers}
            people={people}
            answers={answers}
            voices={{ hasSound: sound !== null, areAnswersLoading, isFull, answer: answerVoice, remember: rememberVoice }}
            onNameSpeaker={nameSpeaker}
            onRenamePerson={renamePerson}
            onMergeSpeakers={merge}
            isLoading={isLoadingTranscripts}
            error={transcriptError}
            onRetry={onRefetchTranscripts}
            hasMore={hasMore}
            isLoadingMore={isLoadingMore}
            loadMoreFailed={loadMoreFailed}
            totalCount={totalCount}
            loadedCount={loadedCount}
            onLoadMore={onLoadMore}
            heardId={heardId}
            shownId={shownId}
            shownTimes={shownTimes}
            onPlayFrom={sound ? playFrom : undefined}
          />
        }
        player={sound && (
          <MeetingPlayer
            meetingId={meeting.id}
            sound={sound}
            from={playedFrom}
            onPosition={(second) => setHeardId(second === null ? null : lineAt(segments, second, hasMore))}
          />
        )}
      />
    </div>
  );
}
