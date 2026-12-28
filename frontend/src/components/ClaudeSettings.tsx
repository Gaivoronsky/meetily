import React, { useCallback, useEffect, useState } from 'react';
import { Check, Copy } from 'lucide-react';
import { invoke } from '@tauri-apps/api/core';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { SettingsError, SettingsGroup, SettingsRow } from '@/components/ui/settings-group';
import { Switch } from '@/components/ui/switch';
import { AgentSettings } from '@/components/AgentSettings';
import { ClaudeSummarySettings } from '@/components/ClaudeSummarySettings';

interface ClaudeAccess {
  enabled: boolean;
  /** Adds Meetily to Claude Code when run in a terminal */
  claude_code_command: string;
}

/** Lets Claude read the meetings, see src-tauri/src/claude. */
export function ClaudeSettings() {
  const [access, setAccess] = useState<ClaudeAccess | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);

  const load = useCallback(() => {
    invoke<ClaudeAccess>('get_claude_access')
      .then((access) => { setAccess(access); setError(null); })
      .catch((error) => setError(String(error)));
  }, []);
  useEffect(load, [load]);

  const setEnabled = async (enabled: boolean) => {
    try {
      await invoke('set_claude_access', { enabled });
      setAccess((current) => current && { ...current, enabled });
    } catch (error) {
      toast.error('Could not change the setting', { description: String(error) });
    }
  };

  const connectDesktop = async () => {
    try {
      await invoke('connect_claude_desktop');
    } catch (error) {
      toast.error('Could not connect Claude Desktop', { description: String(error) });
    }
  };

  const copyCommand = async () => {
    try {
      await navigator.clipboard.writeText(access!.claude_code_command);
      setCopied(true);
      setTimeout(() => setCopied(false), 2000);
    } catch (error) {
      toast.error('Could not copy the command', { description: String(error) });
    }
  };

  return (
    <div className="space-y-5">
      <ClaudeSummarySettings title="Summaries and chat" />
      <AgentSettings />

      {(access || error) && (
        <SettingsGroup
          title="Claude apps"
          description="Ask Claude about your meetings in its own app."
          footer={access?.enabled
            && 'Meetily does not have to be open. If you move or rename the app, connect it again.'}
        >
          {error && (
            <SettingsError message="Could not load the Claude settings" error={error} onRetry={load} />
          )}
          {access && (
            <SettingsRow
              htmlFor="claude-access"
              label="Let Claude read meetings"
              description="Claude can list, search and read all meetings on this computer, but cannot change or delete them. The parts it reads are sent to Anthropic with your conversation."
            >
              <Switch id="claude-access" aria-describedby="claude-access-about" checked={access.enabled} onCheckedChange={setEnabled} />
            </SettingsRow>
          )}
          {access?.enabled && (
            <>
              <SettingsRow
                label="Claude Desktop"
                description="Claude opens and asks you to install the Meetily extension. This is needed once."
              >
                <Button variant="outline" onClick={connectDesktop}>Add to Claude</Button>
              </SettingsRow>
              <SettingsRow
                className="items-start"
                label="Claude Code in a terminal"
                description={
                  <>
                    Run this command once.
                    <code className="selectable mt-1.5 block break-words rounded-md border border-line-strong bg-[var(--field)] px-2.5 py-2 text-ink">
                      {access.claude_code_command}
                    </code>
                  </>
                }
              >
                <Button variant="outline" size="icon" onClick={copyCommand} title="Copy the command">
                  {copied ? <Check className="text-ok-ink" /> : <Copy />}
                </Button>
                <span role="status" className="sr-only">{copied ? 'Copied' : ''}</span>
              </SettingsRow>
            </>
          )}
        </SettingsGroup>
      )}
    </div>
  );
}
