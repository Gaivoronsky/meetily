import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { History } from 'lucide-react';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuLabel, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';

interface SummaryVersion {
  id: number;
  created_at: string;
  /** Its first words */
  beginning: string;
}

interface SummaryVersionsMenuProps {
  meetingId: string;
  /** Changes whenever there can be new versions */
  revision: unknown;
  /** Changes by hand that are not saved yet would be lost */
  isDirty: boolean;
  /** Gets the summary as it is stored */
  onRestore: (summary: unknown) => void;
}

const written = (time: string) => new Date(time).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' });

/** Every generated summary is kept. Nothing is shown as long as there is only one. */
export function SummaryVersionsMenu({ meetingId, revision, isDirty, onRestore }: SummaryVersionsMenuProps) {
  const [versions, setVersions] = useState<SummaryVersion[]>([]);
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    let isCurrent = true;
    invoke<SummaryVersion[]>('get_summary_versions', { meetingId })
      .then((found) => { if (isCurrent) setVersions(found); })
      .catch((error) => console.error('Failed to load the earlier summaries:', error));
    return () => { isCurrent = false; };
  }, [meetingId, revision, attempt]);

  const restore = async (id: number) => {
    try {
      onRestore(await invoke('restore_summary_version', { meetingId, id }));
    } catch (error) {
      toast.error('Could not restore the summary', { description: String(error) });
    }
    setAttempt((count) => count + 1);
  };

  if (versions.length === 0) return null;
  const title = isDirty ? 'Save your changes to see earlier summaries' : 'Earlier summaries';
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button variant="ghost" size="icon" title={title} aria-label="Earlier summaries" disabled={isDirty}><History /></Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="max-h-80 w-80 overflow-y-auto">
        <DropdownMenuLabel>Earlier summaries</DropdownMenuLabel>
        {versions.map(({ id, created_at, beginning }) => (
          <DropdownMenuItem key={id} onClick={() => void restore(id)} className="h-auto flex-col items-start gap-0 py-1.5">
            <span>{written(created_at)}</span>
            {beginning && <span className="w-full truncate text-xs text-ink-muted">{beginning}</span>}
          </DropdownMenuItem>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
