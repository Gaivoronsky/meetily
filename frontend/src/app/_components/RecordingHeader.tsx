import { getCurrentWindow } from '@tauri-apps/api/window';
import { FileText, Minimize2, PanelLeftOpen } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { PageHeader } from '@/components/ui/page-header';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { useMeetingStage } from '@/contexts/MeetingStageContext';
import { useRecordingState } from '@/contexts/RecordingStateContext';
import { useRecordingWindow } from '@/contexts/RecordingWindowContext';
import { useTemplates } from '@/hooks/meeting-details/useTemplates';
import { formatDuration } from '@/lib/time';
import { cn } from '@/lib/utils';
import { VoiceWave } from './VoiceWave';

const minimize = () => {
  getCurrentWindow().minimize().catch((error) => console.error('Failed to minimize the window:', error));
};

/** The same setting as in Settings > Summary. The summary of this recording begins with it. */
function NextTemplate() {
  const { change } = useRecordingWindow();
  const { availableTemplates, selectedTemplate, isLoading } = useTemplates();
  const isKnown = !isLoading && availableTemplates.length > 0;
  return (
    <Select value={isKnown ? selectedTemplate : ''} onValueChange={(template) => change({ template })} disabled={!isKnown}>
      <SelectTrigger
        aria-label="Template of the summary"
        title="Template of the summary"
        // Like the round buttons beside it, and as wide as its text
        className="w-auto max-w-44 gap-1.5 rounded-full border-0 bg-raised pl-3 pr-2 shadow-glass hover:bg-raised-hover"
      >
        <FileText aria-hidden="true" className="size-3.5 shrink-0" />
        <SelectValue placeholder="Template" />
      </SelectTrigger>
      <SelectContent>
        {availableTemplates.map(({ id, name }) => <SelectItem key={id} value={id}>{name}</SelectItem>)}
      </SelectContent>
    </Select>
  );
}

/**
 * Top of the page while something is recorded and saved. RecordingControls puts its buttons into it, left of the one for
 * the sidebar. They keep their place when that one goes: a second click would hit the stop otherwise.
 */
export function RecordingHeader() {
  const { isRecording, isPaused, isStopping, activeDuration } = useRecordingState();
  const { isSidebarHidden, showSidebar } = useMeetingStage();

  return (
    <PageHeader
      className={cn('relative border-b pl-3', isSidebarHidden && 'macos:pl-[84px]')}
      title={<span className="sr-only">Recording</span>}
      leading={(
        <>
          <Button variant="glass" size="icon" title="Minimize" aria-label="Minimize" onClick={minimize}><Minimize2 /></Button>
          <NextTemplate />
        </>
      )}
    >
      {isRecording && !isStopping && (
        <p className="absolute inset-y-0 left-1/2 flex -translate-x-1/2 items-center gap-2.5 tabular-nums text-ink-muted">
          <VoiceWave isPaused={isPaused} />
          {isPaused && <span className="text-warn-ink">Paused</span>}
          {formatDuration(activeDuration ?? 0)}
        </p>
      )}
      {isSidebarHidden && (
        <Button variant="glass" size="icon" title="Show the sidebar" aria-label="Show the sidebar" onClick={showSidebar}>
          <PanelLeftOpen />
        </Button>
      )}
    </PageHeader>
  );
}
