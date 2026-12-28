"use client";
import { useCallback, useState, useEffect, useLayoutEffect, useMemo, useRef } from 'react';
import { Copy, PanelRight } from 'lucide-react';
import { MeetingSummary, SummaryProcessResponse, TranscriptSegmentData } from '@/types';
import { Button } from '@/components/ui/button';
import Analytics from '@/lib/analytics';
import { invoke } from '@tauri-apps/api/core';
import { toast } from 'sonner';
import { MeetingActions } from '@/components/MeetingDetails/MeetingActions';
import { MeetingHeader } from '@/components/MeetingDetails/MeetingHeader';
import { TranscriptPanel } from '@/components/MeetingDetails/TranscriptPanel';
import { SummaryToolbar } from '@/components/MeetingDetails/SummaryToolbar';
import { SummaryPanel } from '@/components/MeetingDetails/SummaryPanel';
import { ChatPanel } from '@/components/MeetingDetails/ChatPanel';
import { NotesPanel } from '@/components/MeetingDetails/NotesPanel';
import { CLAUDE_CODE_MODELS } from '@/components/ClaudeCodeStatus';
import { MeetingDetailsSplitView, type MeetingDetailsTab } from '@/components/MeetingDetails/MeetingDetailsSplitView';
import { ModelConfig } from '@/components/ModelSettingsModal';
import { hasVisibleSummaryContent, parseSummaryContent } from '@/lib/summary-content';

// Custom hooks
import { useMeetingData } from '@/hooks/meeting-details/useMeetingData';
import { useSummaryGeneration } from '@/hooks/meeting-details/useSummaryGeneration';
import { useTemplates } from '@/hooks/meeting-details/useTemplates';
import { useCopyOperations } from '@/hooks/meeting-details/useCopyOperations';
import { useMeetingOperations } from '@/hooks/meeting-details/useMeetingOperations';
import { useMeetingSpeakers } from '@/hooks/useMeetingSpeakers';
import { useConfig } from '@/contexts/ConfigContext';

/** A narrower page shows the transcript as a tab. The sidebar is not a part of the page. */
const WIDE_PAGE = 760;
const TRANSCRIPT_OPEN_KEY = 'meetily.meetingDetails.transcriptOpen';

export default function PageContent({
  meeting,
  summaryData,
  initialSummary,
  shouldAutoGenerate = false,
  onAutoGenerateComplete,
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
}: {
  meeting: any;
  summaryData: MeetingSummary | null;
  initialSummary: SummaryProcessResponse | null;
  shouldAutoGenerate?: boolean;
  onAutoGenerateComplete?: () => void;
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
}) {
  // State
  const [customPrompt, setCustomPrompt] = useState<string>('');
  const [activeTab, setActiveTab] = useState<MeetingDetailsTab>('transcript');
  const [isTranscriptOpen, setIsTranscriptOpen] = useState(() => localStorage.getItem(TRANSCRIPT_OPEN_KEY) !== 'false');

  // Ref to store the modal open function from SummaryToolbar
  const openModelSettingsRef = useRef<(() => void) | null>(null);
  const autoSwitchedSummaryMeetingIdsRef = useRef(new Set<string>());
  const manuallySelectedTabMeetingIdsRef = useRef(new Set<string>());
  const autoGenerationStartedMeetingIdRef = useRef<string | null>(null);

  const pageRef = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(0);
  const isWide = width >= WIDE_PAGE;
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
  const templates = useTemplates();
  const { speakers, rename, merge } = useMeetingSpeakers(meeting.id, segments, onRefetchTranscripts);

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

      toast.success('Model settings saved successfully');
    } catch (error) {
      console.error('Failed to save model config:', error);
      toast.error('Failed to save model settings');
    }
  };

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
    // A wide page shows the transcript next to it
    isSummaryShown: isWide ? activeTab !== 'chat' : activeTab === 'summary',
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

  // Track page view
  useEffect(() => {
    Analytics.trackPageView('meeting_details');
  }, []);

  useEffect(() => {
    if (
      (meetingData.aiSummary || summaryGeneration.summaryStatus === 'completed')
      && !autoSwitchedSummaryMeetingIdsRef.current.has(meeting.id)
      && !manuallySelectedTabMeetingIdsRef.current.has(meeting.id)
    ) {
      autoSwitchedSummaryMeetingIdsRef.current.add(meeting.id);
      setActiveTab('summary');
    }
  }, [meeting.id, meetingData.aiSummary, summaryGeneration.summaryStatus]);

  // Auto-generate only after the model configuration has settled and the default template is known.
  useEffect(() => {
    if (
      !shouldAutoGenerate
      || summaryGeneration.summaryStatus !== 'idle'
      || isModelConfigLoading
      || templates.isLoading
      || meetingData.transcripts.length === 0
      || autoGenerationStartedMeetingIdRef.current === meeting.id
    ) {
      return;
    }

    autoGenerationStartedMeetingIdRef.current = meeting.id;
    console.log(`🤖 Auto-generating summary with ${modelConfig.provider}/${modelConfig.model}...`);
    onAutoGenerateComplete?.();
    void summaryGeneration.handleGenerateSummary('');
  }, [
    shouldAutoGenerate,
    meeting.id,
    meetingData.transcripts.length,
    isModelConfigLoading,
    templates.isLoading,
    modelConfig.provider,
    modelConfig.model,
    summaryGeneration.handleGenerateSummary,
    summaryGeneration.summaryStatus,
    onAutoGenerateComplete,
  ]);

  const { summaryStatus, summaryError } = summaryGeneration;
  const isGenerating = summaryStatus === 'processing' || summaryStatus === 'summarizing' || summaryStatus === 'regenerating';
  const hasSummary = hasVisibleSummaryContent(meetingData.aiSummary);
  const hasTranscript = meetingData.transcripts.length > 0;
  const isClaude = summaryModelConfig.provider === 'claude-code';

  const generateSummary = () => {
    Analytics.trackButtonClick('generate_summary', 'meeting_details');
    void summaryGeneration.handleGenerateSummary(customPrompt);
  };

  const copyTranscript = () => {
    Analytics.trackButtonClick('copy_transcript', 'meeting_details');
    void copyOperations.handleCopyTranscript();
  };

  const toggleTranscript = () => {
    localStorage.setItem(TRANSCRIPT_OPEN_KEY, String(!isTranscriptOpen));
    setIsTranscriptOpen(!isTranscriptOpen);
  };
  const toggleTitle = isTranscriptOpen ? 'Hide transcript' : 'Show transcript';

  return (
    <div ref={pageRef} className="flex h-full min-w-0 flex-col">
      <MeetingHeader
        meeting={meeting}
        title={meetingData.meetingTitle}
        onRename={meetingData.renameMeeting}
        speakers={speakers}
      >
        <MeetingActions
          meetingId={meeting.id}
          title={meetingData.meetingTitle}
          folderPath={meeting.folder_path}
          hasTranscript={totalCount > 0}
          onCopyTranscript={copyTranscript}
          onExport={copyOperations.handleExport}
          onOpenFolder={meetingOperations.handleOpenMeetingFolder}
          onRefetchTranscripts={onRefetchTranscripts}
        />
        {isWide && (
          <Button
            variant="glass"
            size="icon"
            title={toggleTitle}
            aria-label={toggleTitle}
            onClick={toggleTranscript}
          >
            <PanelRight />
          </Button>
        )}
      </MeetingHeader>

      <MeetingDetailsSplitView
        width={width}
        isWide={isWide}
        isTranscriptOpen={isTranscriptOpen}
        activeTab={activeTab}
        onTabChange={(tab) => {
          manuallySelectedTabMeetingIdsRef.current.add(meeting.id);
          setActiveTab(tab);
        }}
        summaryToolbar={
          <SummaryToolbar
            meetingId={meeting.id}
            hasTranscript={hasTranscript}
            hasSummary={hasSummary}
            isGenerating={isGenerating}
            isClaude={isClaude}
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
            hasTranscript={hasTranscript}
            hasModel={modelConfig.provider !== null && modelConfig.model !== null}
            isModelLoading={isModelConfigLoading}
            isGenerating={isGenerating}
            isClaude={isClaude}
            error={summaryError}
            context={customPrompt}
            onContextChange={setCustomPrompt}
            onGenerate={generateSummary}
            onSave={meetingData.handleSaveSummary}
            onChange={meetingData.handleSummaryChange}
            onDirtyChange={meetingData.setIsSummaryDirty}
          />
        }
        chat={
          <ChatPanel
            meetingId={meeting.id}
            defaultModel={modelConfig.provider === 'claude-code' ? modelConfig.model : CLAUDE_CODE_MODELS[0]}
            isOpen={activeTab === 'chat'}
          />
        }
        notes={<NotesPanel meetingId={meeting.id} />}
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
            segments={segments}
            speakers={speakers}
            onRenameSpeaker={rename}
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
          />
        }
      />
    </div>
  );
}
