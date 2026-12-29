import React, { useCallback, useEffect, useState } from 'react';
import { ShortcutRow } from '@/components/Settings/ShortcutRow';
import { SettingsError, SettingsGroup } from '@/components/ui/settings-group';
import { useDictation } from '@/contexts/DictationContext';
import { pauseAllShortcuts, useShortcutOwner } from '@/hooks/useShortcutOwner';
import { agentStatus } from '@/lib/agents';

/** The keys that speak an answer to a coding agent. Without a connected agent there is no card, and DeepSeek Harness takes no answer. */
export function AnswerShortcut() {
  const { overview, changeSettings } = useDictation();
  const answerOwner = useShortcutOwner('answer');
  const [isAnyConnected, setIsAnyConnected] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const load = useCallback(async () => {
    try {
      setIsAnyConnected((await agentStatus()).some(({ id, connected }) => connected && id !== 'deepseek'));
      setError(null);
    } catch (reason) {
      setError(String(reason));
    }
  }, []);
  // The hooks can be taken away in the file of the agent
  useEffect(() => {
    void load();
    window.addEventListener('focus', load);
    return () => window.removeEventListener('focus', load);
  }, [load]);

  if (!overview || (!isAnyConnected && error === null)) return null;
  return (
    <SettingsGroup title="Answers to coding agents">
      {error !== null ? <SettingsError message="The settings of the agents cannot be read" error={error} onRetry={load} /> : (
        <ShortcutRow
          id="answer" label="Speak an answer" description="Only while the card is open. Tap to start and to stop, or hold. The dictation shortcut still writes into the program in front."
          value={overview.settings.answer} defaultValue="alt+shift+Space" onChange={(answer) => changeSettings({ answer })} ownerOf={answerOwner} onListening={pauseAllShortcuts}
        />
      )}
    </SettingsGroup>
  );
}
