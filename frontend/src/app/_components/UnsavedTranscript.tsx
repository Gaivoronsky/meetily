import { Copy } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { useTranscripts } from '@/contexts/TranscriptContext';
import { TranscriptPanel } from './TranscriptPanel';

/** The text of a recording that did not become a meeting. The next recording replaces it. */
export function UnsavedTranscript() {
  const { transcripts, copyTranscript } = useTranscripts();
  if (transcripts.length === 0) return null;

  return (
    <section className="overflow-hidden rounded-card border border-line bg-card">
      <div className="flex items-center gap-4 border-b px-4 py-3">
        <div className="flex-1">
          <h2 className="font-medium">The last recording was not saved as a meeting</h2>
          <p className="text-xs text-ink-muted">Its transcript stays here until the next recording.</p>
        </div>
        <Button variant="secondary" onClick={copyTranscript} title="Copy transcript"><Copy /> Copy</Button>
      </div>
      <div className="h-56"><TranscriptPanel isProcessing={false} isStopping={false} isLive={false} /></div>
    </section>
  );
}
