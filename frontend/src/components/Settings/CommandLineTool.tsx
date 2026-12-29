import React, { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { toast } from 'sonner';
import { SettingsGroup, SettingsRow } from '@/components/ui/settings-group';
import { Switch } from '@/components/ui/switch';

/** Puts the command `meetily` where terminals find it, see src-tauri/src/cli.rs */
export function CommandLineTool() {
  const [tool, setTool] = useState<{ isInstalled: boolean; path: string } | null>(null);
  const load = useCallback(async () => {
    try {
      const [isInstalled, path] = await invoke<[boolean, string]>('get_command_line_tool');
      setTool({ isInstalled, path });
    } catch (error) {
      console.error('Failed to look for the command line tool:', error);
    }
  }, []);
  useEffect(() => { void load(); }, [load]);
  if (!tool) return null;

  const change = async (installed: boolean) => {
    setTool({ ...tool, isInstalled: installed });
    try {
      await invoke('set_command_line_tool', { installed });
    } catch (error) {
      toast.error('Could not change the command', { description: String(error) });
    }
    await load();
  };
  return (
    <SettingsGroup title="Terminal">
      <SettingsRow
        htmlFor="command-line-tool" label="The command “meetily”"
        description={tool.isInstalled
          ? <>Try <span className="selectable">meetily help</span>. If a terminal does not find it, add this to ~/.zshrc: <span className="selectable break-words">export PATH=&quot;$HOME/.local/bin:$PATH&quot;</span></>
          : <>Dictations, meetings, words and files in a terminal. The command will be at <span className="selectable break-words">{tool.path}</span>.</>}
      >
        <Switch id="command-line-tool" checked={tool.isInstalled} onCheckedChange={change} />
      </SettingsRow>
    </SettingsGroup>
  );
}
