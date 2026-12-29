import React, { useCallback, useContext, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { X } from 'lucide-react';
import { toast } from 'sonner';
import { ShortcutRow } from '@/components/Settings/ShortcutRow';
import { Button } from '@/components/ui/button';
import { SettingsBlock, SettingsError, SettingsGroup, SettingsRow } from '@/components/ui/settings-group';
import { Switch } from '@/components/ui/switch';
import { DictationContext } from '@/contexts/DictationContext';
import { pauseAllShortcuts, useShortcutOwner } from '@/hooks/useShortcutOwner';

interface AgentStatus {
  id: 'claude-code' | 'codex' | 'cursor' | 'grok' | 'opencode' | 'pi';
  name: string;
  /** It is on this computer */
  found: boolean;
  connected: boolean;
  /** The hooks are from another version of Meetily, and something is missing */
  outdated: boolean;
  /** The settings that are changed */
  file: string;
  /** Why its settings cannot be used */
  problem: string | null;
}

/** Its agents show no card */
interface SilentProject { path: string; name: string }

const ABOUT: Record<AgentStatus['id'], string> = {
  'claude-code': 'Tells when it has finished, asks, needs a permission or stops with an error. Also in sessions that are open now.',
  codex: 'Tells when it has finished, asks or needs a permission. Codex asks you to trust each new hook: /hooks.',
  cursor: 'Tells when it has finished or stops with an error. Your answer is the next message.',
  grok: 'Tells when it has finished or stops with an error, and your answer goes on with the work. When it asks or needs a permission, the card only says so. In sessions that you start from now on.',
  opencode: 'Tells when it has finished, asks, needs a permission or stops with an error. For the terminal of OpenCode 2, after a restart.',
  pi: 'Tells when it has finished or stops with an error. Your answer is the next message. In sessions that you start from now on.',
};

/** What an agent with hooks of an older version does not do */
const MISSING: Partial<Record<AgentStatus['id'], string>> = {
  'claude-code': 'Without them you are not told, for example, that it has stopped with an error. If this does not go away, update the agent first.',
  codex: 'Without them you cannot answer its questions here. Codex asks you to trust the new ones: /hooks.',
  cursor: 'Without them the card does not show its last message.',
};

/** Answers to coding agents by voice, see src-tauri/src/agents. */
export function AgentSettings() {
  const [agents, setAgents] = useState<AgentStatus[]>([]);
  const [silent, setSilent] = useState<SilentProject[]>([]);
  const [error, setError] = useState<string | null>(null);
  const dictation = useContext(DictationContext);
  const answerOwner = useShortcutOwner('answer');

  const load = useCallback(async () => {
    try {
      setAgents(await invoke<AgentStatus[]>('get_agent_status'));
      setSilent(await invoke<SilentProject[]>('get_silent_projects'));
      setError(null);
    } catch (reason) {
      setError(String(reason));
    }
  }, []);
  // A project can become silent on the card while this page is open
  useEffect(() => {
    void load();
    window.addEventListener('focus', load);
    return () => window.removeEventListener('focus', load);
  }, [load]);

  const connect = async (agent: AgentStatus, connected: boolean) => {
    setAgents((shown) => shown.map((other) => (other.id === agent.id ? { ...other, connected } : other)));
    try {
      await invoke('set_agent_connected', { agent: agent.id, connected });
    } catch (reason) {
      toast.error(`Could not change the settings of ${agent.name}`, { description: String(reason) });
    }
    await load();
  };

  const endSilence = async ({ path, name }: SilentProject) => {
    try {
      await invoke('end_silence_of_project', { path });
    } catch (reason) {
      toast.error(`Could not show the cards of ${name}`, { description: String(reason) });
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
      footer={shown.length > 0 && 'A switch adds hooks to the file of that agent, or a file of its own, and takes them away again. A file that is there already is copied first. While the card is open, the agent waits. It goes on in its own window as soon as you return there. In tmux and over SSH the card does not appear.'}
    >
      {error !== null && <SettingsError message="The settings of the agents cannot be read" error={error} onRetry={load} />}
      {shown.map((agent) => (agent.problem ? (
        <SettingsError key={agent.id} message={`The settings of ${agent.name} cannot be used`} error={agent.problem} onRetry={load} />
      ) : (
        <SettingsRow key={agent.id} htmlFor={`agent-${agent.id}`} label={agent.name} description={agent.found ? <>{ABOUT[agent.id]} <span className="selectable break-words">{agent.file}</span></> : 'It is not installed.'}>
          <Switch id={`agent-${agent.id}`} checked={agent.connected} disabled={!agent.found && !agent.connected} onCheckedChange={(connected) => connect(agent, connected)} />
        </SettingsRow>
      )))}
      {shown.filter(({ outdated }) => outdated).map((agent) => (
        <SettingsRow key={agent.id} label={`Some hooks of ${agent.name} are missing`} description={MISSING[agent.id] ?? 'They are from another version of Meetily.'}>
          <Button variant="outline" onClick={() => connect(agent, true)}>Add them</Button>
        </SettingsRow>
      ))}
      {isAnyConnected && silent.length > 0 && (
        <SettingsBlock className="flex flex-wrap items-center gap-1.5 text-sm">
          <span className="mr-1">No cards from:</span>
          {silent.map((project) => (
            <Button key={project.path} size="sm" variant="outline" title={`Show the cards of ${project.path} again`} onClick={() => endSilence(project)}>
              <span className="max-w-72 truncate">{project.name}</span> <X className="text-ink-muted" />
            </Button>
          ))}
        </SettingsBlock>
      )}
      {isAnyConnected && dictation?.overview && (
        <ShortcutRow
          id="answer" label="Speak an answer" description="Only while the card is open. Tap to start and to stop, or hold. The dictation shortcut still writes into the program in front."
          value={dictation.overview.settings.answer} defaultValue="alt+shift+Space" onChange={(answer) => dictation.changeSettings({ answer })} ownerOf={answerOwner} onListening={pauseAllShortcuts}
        />
      )}
    </SettingsGroup>
  );
}
