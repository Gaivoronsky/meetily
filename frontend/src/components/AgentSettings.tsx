import React, { useCallback, useContext, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { toast } from 'sonner';
import { ShortcutRow } from '@/components/Settings/ShortcutRow';
import { SettingsError, SettingsGroup, SettingsRow } from '@/components/ui/settings-group';
import { Switch } from '@/components/ui/switch';
import { DictationContext } from '@/contexts/DictationContext';
import { pauseAllShortcuts, useShortcutOwner } from '@/hooks/useShortcutOwner';

interface AgentStatus {
  id: 'claude-code' | 'codex' | 'cursor';
  name: string;
  /** It is on this computer */
  found: boolean;
  connected: boolean;
  /** The settings that are changed */
  file: string;
  /** Why its settings cannot be used */
  problem: string | null;
}

const ABOUT: Record<AgentStatus['id'], string> = {
  'claude-code': 'Tells when it has finished, asks or needs a permission. Also in sessions that are open now.',
  codex: 'Tells when it has finished or needs a permission. Codex asks you once to trust the hooks: /hooks.',
  cursor: 'Tells when it has finished. Your answer is the next message.',
};

/** Answers to coding agents by voice, see src-tauri/src/agents. */
export function AgentSettings() {
  const [agents, setAgents] = useState<AgentStatus[]>([]);
  const [error, setError] = useState<string | null>(null);
  const dictation = useContext(DictationContext);
  const answerOwner = useShortcutOwner('answer');

  const load = useCallback(async () => {
    try {
      setAgents(await invoke<AgentStatus[]>('get_agent_status'));
      setError(null);
    } catch (reason) {
      setError(String(reason));
    }
  }, []);
  useEffect(() => { void load(); }, [load]);

  const connect = async (agent: AgentStatus, connected: boolean) => {
    setAgents((shown) => shown.map((other) => (other.id === agent.id ? { ...other, connected } : other)));
    try {
      await invoke('set_agent_connected', { agent: agent.id, connected });
    } catch (reason) {
      toast.error(`Could not change the settings of ${agent.name}`, { description: String(reason) });
    }
    await load();
  };

  // Claude Code is always shown, so that one can see what this is for
  const shown = agents.filter(({ id, found, connected }) => id === 'claude-code' || found || connected);
  if (error === null && shown.length === 0) return null;
  const isAnyConnected = shown.some(({ connected }) => connected);
  return (
    <SettingsGroup
      title="Answer coding agents by voice"
      description="When an agent waits for you while you are in another program, a card appears. Answer it by voice, or type."
      footer={shown.length > 0 && 'A switch adds hooks to the file of that agent and takes them away again. While the card is open, the agent waits. It goes on in its own window as soon as you return there. In tmux and over SSH the card does not appear.'}
    >
      {error !== null && <SettingsError message="The settings of the agents cannot be read" error={error} onRetry={load} />}
      {shown.map((agent) => (agent.problem ? (
        <SettingsError key={agent.id} message={`The settings of ${agent.name} cannot be used`} error={agent.problem} onRetry={load} />
      ) : (
        <SettingsRow key={agent.id} htmlFor={`agent-${agent.id}`} label={agent.name} description={agent.found ? <>{ABOUT[agent.id]} <span className="selectable break-words">{agent.file}</span></> : 'It is not installed.'}>
          <Switch id={`agent-${agent.id}`} checked={agent.connected} disabled={!agent.found && !agent.connected} onCheckedChange={(connected) => connect(agent, connected)} />
        </SettingsRow>
      )))}
      {isAnyConnected && dictation?.overview && (
        <ShortcutRow
          id="answer" label="Speak an answer" description="Only while the card is open. Tap to start and to stop, or hold. The dictation shortcut still writes into the program in front."
          value={dictation.overview.settings.answer} defaultValue="alt+shift+Space" onChange={(answer) => dictation.changeSettings({ answer })} ownerOf={answerOwner} onListening={pauseAllShortcuts}
        />
      )}
    </SettingsGroup>
  );
}
