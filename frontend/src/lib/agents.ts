import { invoke } from '@tauri-apps/api/core';

export interface AgentStatus {
  id: 'claude-code' | 'codex' | 'cursor' | 'grok' | 'opencode' | 'pi' | 'deepseek';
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

/** Claude Code is asked for its version before it is connected. Two sections show what depends on it, so the next one waits for that. */
let lastChange: Promise<unknown> = Promise.resolve();

export async function agentStatus(): Promise<AgentStatus[]> {
  await lastChange;
  return invoke<AgentStatus[]>('get_agent_status');
}

export function connectAgent(agent: AgentStatus['id'], connected: boolean): Promise<void> {
  const change = invoke<void>('set_agent_connected', { agent, connected });
  lastChange = Promise.allSettled([lastChange, change]);
  return change;
}
