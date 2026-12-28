import React, { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { AlertCircle, CheckCircle2, Loader2 } from 'lucide-react';
import { Button } from '@/components/ui/button';

/** Names that always mean the latest model of a family. The first is the default. */
export const CLAUDE_CODE_MODELS = ['opus', 'sonnet', 'haiku', 'fable'];

/** For example "Claude Opus" */
export const claudeModelName = (model: string) => `Claude ${model.charAt(0).toUpperCase()}${model.slice(1)}`;

interface Status {
  installed: boolean;
  signed_in: boolean;
  version: string | null;
}

/** Whether summaries by Claude Code can work, see src-tauri/src/summary/claude_code.rs. */
export function ClaudeCodeStatus() {
  const [status, setStatus] = useState<Status | null>(null);

  const check = useCallback(async () => {
    setStatus(null);
    try {
      setStatus(await invoke<Status>('get_claude_code_status'));
    } catch (error) {
      console.error('Failed to check Claude Code:', error);
      setStatus({ installed: false, signed_in: false, version: null });
    }
  }, []);
  useEffect(() => { void check(); }, [check]);

  const isReady = status?.installed && status.signed_in;
  return (
    // The rows are as high as the button, so that nothing below moves when the answer comes
    <div className="space-y-0.5 text-sm">
      {!status ? (
        <p className="flex min-h-7 items-center gap-2 text-ink-muted">
          <Loader2 className="size-4 animate-spin" /> Checking Claude Code...
        </p>
      ) : (
        <div className="flex min-h-7 items-center gap-2">
          {isReady
            ? <CheckCircle2 className="size-4 shrink-0 text-ok-ink" />
            : <AlertCircle className="size-4 shrink-0 text-warn-ink" />}
          <span className="flex-1">
            {isReady && `Claude Code ${status.version ?? ''} is ready.`}
            {!status.installed && 'Claude Code is not installed. Get it from claude.com/claude-code and sign in.'}
            {status.installed && !status.signed_in
              && 'Claude Code is not signed in. Run "claude" in a terminal and sign in.'}
          </span>
          {!isReady && <Button variant="outline" onClick={check}>Check again</Button>}
        </div>
      )}
      {/* Always visible: next to it the user agrees to this */}
      <p className="text-xs text-ink-muted">
        Transcripts are sent to Anthropic through your Claude account and count toward its limits.
      </p>
    </div>
  );
}
