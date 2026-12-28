import React, { useCallback, useContext, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { toast } from 'sonner';
import { ShortcutRow } from '@/components/Settings/ShortcutRow';
import { SettingsError, SettingsGroup, SettingsRow } from '@/components/ui/settings-group';
import { Switch } from '@/components/ui/switch';
import { DictationContext } from '@/contexts/DictationContext';
import { pauseAllShortcuts, useShortcutOwner } from '@/hooks/useShortcutOwner';

interface AgentStatus {
  /** Only macOS has the card */
  supported: boolean;
  /** Claude Code is on this computer */
  found: boolean;
  connected: boolean;
  /** The settings that are changed */
  file: string;
  /** Why the settings of Claude Code cannot be used */
  problem: string | null;
}

/** Answers to Claude Code by voice, see src-tauri/src/agents. */
export function AgentSettings() {
  const [status, setStatus] = useState<AgentStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  const dictation = useContext(DictationContext);
  const answerOwner = useShortcutOwner('answer');

  const load = useCallback(async () => {
    try {
      setStatus(await invoke<AgentStatus>('get_agent_status'));
      setError(null);
    } catch (reason) {
      setError(String(reason));
    }
  }, []);
  useEffect(() => { void load(); }, [load]);

  const connect = async (connected: boolean) => {
    setStatus((shown) => shown && { ...shown, connected });
    try {
      await invoke('set_agent_connected', { connected });
    } catch (reason) {
      toast.error('Could not change the settings of Claude Code', { description: String(reason) });
    }
    await load();
  };

  if (status && !status.supported) return null;
  const problem = error ?? status?.problem;
  return (
    <SettingsGroup
      title="Answer Claude Code by voice"
      description="When it finishes, asks something or needs a permission while you are in another program, a card appears. Answer it by voice, or type."
      footer={`Adds three hooks to ${status?.file ?? 'the settings of Claude Code'} and takes them away again. While the card is open, Claude Code waits. It goes on in the terminal as soon as you return there. In tmux and over SSH the card does not appear.`}
    >
      {problem ? <SettingsError message="The settings of Claude Code cannot be used" error={problem} onRetry={load} /> : <>
        <SettingsRow
          htmlFor="agent-card" label="Show the card"
          description={status && !status.found ? 'Claude Code is not installed.' : 'Also for sessions that are open now.'}
        >
          <Switch id="agent-card" checked={status?.connected ?? false} disabled={!status || (!status.found && !status.connected)} onCheckedChange={connect} />
        </SettingsRow>
        {status?.connected && dictation?.overview && (
          <ShortcutRow
            id="answer" label="Speak an answer" description="Only while the card is open. Tap to start and to stop, or hold. The dictation shortcut still writes into the program in front."
            value={dictation.overview.settings.answer} defaultValue="alt+shift+Space" onChange={(answer) => dictation.changeSettings({ answer })} ownerOf={answerOwner} onListening={pauseAllShortcuts}
          />
        )}
      </>}
    </SettingsGroup>
  );
}
