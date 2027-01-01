import React, { useCallback, useEffect, useState } from 'react';
import { Check, Copy } from 'lucide-react';
import { invoke } from '@tauri-apps/api/core';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { SettingsError, SettingsGroup, SettingsRow } from '@/components/ui/settings-group';
import { Switch } from '@/components/ui/switch';
import { ClaudeSummarySettings } from '@/components/ClaudeSummarySettings';

/** What Claude may use, see src-tauri/src/claude/access.rs */
interface Allowed {
  /** To read the meetings */
  enabled: boolean;
  /** To read the dictations */
  dictations: boolean;
  /** To read and change the words of dictation */
  vocabulary: boolean;
  /** With `vocabulary` also what is written instead of a word */
  replacements: boolean;
}

interface ClaudeAccess extends Allowed {
  /** There is dictation only on macOS */
  has_dictation: boolean;
  /** Adds Tandem to Claude Code when run in a terminal, or puts an older connection right */
  claude_code_command: string;
  /** What it is called there, usually one name or none */
  claude_code_names: string[];
  /** The app is not any more where the connections lead to: it was moved or renamed */
  is_claude_code_lost: boolean;
  is_claude_desktop_lost: boolean;
}

function aboutClaudeCode({ claude_code_names: names, is_claude_code_lost: isLost }: ClaudeAccess): React.ReactNode {
  if (names.length > 1) return `It is connected ${names.length} times, as ${names.map((name) => `“${name}”`).join(' and ')}. This command leaves the first one.`;
  if (isLost) return <span className="text-warn-ink">The connection “{names[0]}” leads to the old place of the app. Run this command to connect it again.</span>;
  return names.length === 1 ? `It is connected, as “${names[0]}”. This command connects it again, if you ever need that.` : 'Run this command once.';
}

/** Lets Claude read meetings and dictations, see src-tauri/src/claude. */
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
  // The command was run in a terminal meanwhile. The switches stay as they are: one of them may be on its way to the disk.
  useEffect(() => {
    const refresh = () => {
      invoke<ClaudeAccess>('get_claude_access')
        .then(({ enabled, dictations, vocabulary, replacements, ...connections }) => setAccess((shown) => shown && { ...shown, ...connections }))
        .catch((error) => console.error('Failed to look at the connections of Claude:', error));
    };
    window.addEventListener('focus', refresh);
    return () => window.removeEventListener('focus', refresh);
  }, []);

  const allow = async (choice: Partial<Allowed>) => {
    const next = { ...access!, ...choice };
    // At once: all of them are saved together, so the next switch must know about this one
    setAccess(next);
    const { enabled, dictations, vocabulary, replacements } = next;
    try {
      await invoke('set_claude_access', { access: { enabled, dictations, vocabulary, replacements } });
    } catch (error) {
      toast.error('Could not change the setting', { description: String(error) });
      load();
    }
  };

  const connectDesktop = async () => {
    try {
      await invoke('connect_claude_desktop');
      setAccess((shown) => shown && { ...shown, is_claude_desktop_lost: false });
    } catch (error) {
      toast.error('Could not connect Claude Desktop', { description: String(error), duration: 10_000 });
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

  const isAnyAllowed = access && (access.enabled || access.dictations || access.vocabulary);
  return (
    <div className="space-y-5">
      <ClaudeSummarySettings title="Summaries" />

      {(access || error) && (
        <SettingsGroup
          title="Claude apps"
          description="Ask Claude about your meetings and dictations in its own app."
          footer={isAnyAllowed
            && 'Tandem does not have to be open. If you move or rename the app, connect it again.'}
        >
          {error && (
            <SettingsError message="Could not load the Claude settings" error={error} onRetry={load} />
          )}
          {access && (
            <SettingsRow
              htmlFor="claude-access"
              label="Let Claude read meetings"
              description="Claude can list, search and read all meetings and tasks on this computer, also tasks that you have written yourself, but cannot change or delete them. The parts it reads are sent to Anthropic with your conversation."
            >
              <Switch id="claude-access" aria-describedby="claude-access-about" checked={access.enabled} onCheckedChange={(enabled) => allow({ enabled })} />
            </SettingsRow>
          )}
          {access?.has_dictation && (
            <>
              <SettingsRow
                htmlFor="claude-dictations"
                label="Let Claude read dictations"
                description="Everything you have dictated into other programs, also messages and mails. The parts it reads are sent to Anthropic. What you had copied or selected is left out, unless it became a part of your text."
              >
                <Switch id="claude-dictations" aria-describedby="claude-dictations-about" checked={access.dictations} onCheckedChange={(dictations) => allow({ dictations })} />
              </SettingsRow>
              <SettingsRow
                htmlFor="claude-vocabulary"
                label="Let Claude change the vocabulary"
                description="Claude can read the vocabulary, also what is written instead of a word, such as your address. It can add and remove how words and names are spelled. To change what is written instead of a word, it needs another switch, which appears below."
              >
                <Switch id="claude-vocabulary" aria-describedby="claude-vocabulary-about" checked={access.vocabulary} onCheckedChange={(vocabulary) => allow(vocabulary ? { vocabulary } : { vocabulary, replacements: false })} />
              </SettingsRow>
              {access.vocabulary && (
                <SettingsRow
                  htmlFor="claude-replacements"
                  label="Let Claude change replacements"
                  description="Claude can also add, change and remove what is written instead of a word. That text goes into every program that you dictate into, without a question. Tandem tells you each change, and you can undo it on the page Vocabulary. After such a text Return is not pressed in terminals and AI chats."
                >
                  <Switch id="claude-replacements" aria-describedby="claude-replacements-about" checked={access.replacements} onCheckedChange={(replacements) => allow({ replacements })} />
                </SettingsRow>
              )}
            </>
          )}
          {access && isAnyAllowed && (
            <>
              <SettingsRow
                label="Claude Desktop"
                description={access.is_claude_desktop_lost
                  ? <span className="text-warn-ink">Claude looks for the app at its old place. Add it again and confirm the installation in Claude.</span>
                  : 'Claude opens and asks you to install the Tandem extension. This is needed once.'}
              >
                <Button variant="outline" onClick={connectDesktop}>Add to Claude</Button>
              </SettingsRow>
              <SettingsRow
                className="items-start"
                label="Claude Code in a terminal"
                description={
                  <>
                    {aboutClaudeCode(access)}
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
