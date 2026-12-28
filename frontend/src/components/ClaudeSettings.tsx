import React, { useEffect, useState } from 'react';
import { Check, Copy } from 'lucide-react';
import { invoke } from '@tauri-apps/api/core';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { Switch } from '@/components/ui/switch';
import { ClaudeSummarySettings } from '@/components/ClaudeSummarySettings';

interface ClaudeAccess {
  enabled: boolean;
  /** Adds Meetily to Claude Code when run in a terminal */
  claude_code_command: string;
}

/** Lets Claude read the meetings, see src-tauri/src/claude. */
export function ClaudeSettings() {
  const [access, setAccess] = useState<ClaudeAccess | null>(null);
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    invoke<ClaudeAccess>('get_claude_access')
      .then(setAccess)
      .catch((error) => toast.error('Could not load the Claude settings', { description: String(error) }));
  }, []);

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
    await navigator.clipboard.writeText(access!.claude_code_command);
    setCopied(true);
    setTimeout(() => setCopied(false), 2000);
  };

  if (!access) return null;

  return (
    <div className="space-y-6">
      <div>
        <h3 className="text-lg font-semibold mb-4">Claude</h3>
        <p className="text-sm text-gray-600">
          Claude can write the summaries in Meetily, and answer questions about your meetings in its own app.
        </p>
      </div>

      <ClaudeSummarySettings />

      <div className="flex items-center justify-between gap-4 p-4 border rounded-lg">
        <div className="flex-1">
          <div className="font-medium">Let Claude Read Meetings</div>
          <div className="text-sm text-gray-600">
            Claude can list, search and read all meetings on this computer, but cannot change or delete
            them. The parts it reads are sent to Anthropic with your conversation.
          </div>
        </div>
        <Switch
          aria-label="Let Claude Read Meetings"
          checked={access.enabled}
          onCheckedChange={setEnabled}
        />
      </div>

      {access.enabled && (
        <>
          <div className="flex items-center justify-between gap-4 p-4 border rounded-lg">
            <div className="flex-1">
              <div className="font-medium">Claude Desktop</div>
              <div className="text-sm text-gray-600">
                Claude opens and asks you to install the Meetily extension. This is needed once.
              </div>
            </div>
            <Button variant="outline" onClick={connectDesktop}>Add to Claude</Button>
          </div>

          <div className="p-4 border rounded-lg space-y-3">
            <div>
              <div className="font-medium">Claude Code in a Terminal</div>
              <div className="text-sm text-gray-600">Run this command once.</div>
            </div>
            <div className="flex items-start gap-2">
              <code className="flex-1 p-3 text-xs bg-gray-100 rounded-md break-all select-text">
                {access.claude_code_command}
              </code>
              <Button variant="outline" size="sm" onClick={copyCommand} title="Copy the command">
                {copied ? <Check /> : <Copy />}
              </Button>
            </div>
          </div>

          <p className="text-sm text-gray-600">
            Meetily does not have to be open. If you move or rename the app, connect it again.
          </p>
        </>
      )}
    </div>
  );
}
