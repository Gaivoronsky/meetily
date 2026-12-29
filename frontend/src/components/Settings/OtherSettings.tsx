import React, { useContext } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { BetaSettings } from '@/components/BetaSettings';
import { OtherPrograms } from '@/components/Dictation/OtherPrograms';
import { CommandLineTool } from '@/components/Settings/CommandLineTool';
import { DictationNotLoaded } from '@/components/Settings/DictationNotLoaded';
import { SettingsGroup, SettingsRow } from '@/components/ui/settings-group';
import { Switch } from '@/components/ui/switch';
import { useDictation, type DictationOverview } from '@/contexts/DictationContext';
import { RecordingWindowContext } from '@/contexts/RecordingWindowContext';

function DictationExtras({ overview }: { overview: DictationOverview }) {
  const { reload, changeSettings } = useDictation();
  const hasWindow = useContext(RecordingWindowContext)?.settings?.style !== 'none';
  const { settings, trusted, sees_screen: seesScreen } = overview;
  const letDraw = async (draws: boolean) => {
    changeSettings({ draws });
    if (!draws) return;
    await invoke('ask_for_drawing_permission').catch((reason) => console.error('Failed to ask for the permission:', reason));
    await reload();
  };
  const drawingNeeds = !trusted ? 'Accessibility' : !seesScreen ? 'Screen & System Audio Recording' : null;

  return (
    <>
      <SettingsGroup title="Dictation">
        <SettingsRow htmlFor="menu-bar-dictates" label="Dictate with a click in the menu bar" description="The right mouse button opens the menu then.">
          <Switch id="menu-bar-dictates" checked={settings.menu_bar_dictates} onCheckedChange={(menu_bar_dictates) => changeSettings({ menu_bar_dictates })} />
        </SettingsRow>
        <SettingsRow
          htmlFor="window-stays" label="Keep the window open"
          description={hasWindow ? 'It shows the text after a dictation until you close it.' : 'Requires the classic or the mini window, see Settings > Appearance.'}
        >
          <Switch
            id="window-stays" aria-describedby="window-stays-about" checked={hasWindow && settings.window_stays} disabled={!hasWindow}
            onCheckedChange={(window_stays) => changeSettings({ window_stays })}
          />
        </SettingsRow>
        <SettingsRow
          htmlFor="draws" label="Draw on the screen"
          description={`Tap Left Shift twice to start, and hold it to draw while you speak. What you draw on comes into the text as a picture.${drawingNeeds ? ` Works after you allow Meetily in ${drawingNeeds}.` : ''}`}
        >
          <Switch id="draws" checked={settings.draws} onCheckedChange={letDraw} />
        </SettingsRow>
      </SettingsGroup>

      <SettingsGroup title="What the voice model hears">
        <SettingsRow htmlFor="shortens-pauses" label="Shorten long pauses" description="Voice models can invent words in silence. Off, they also get pauses of more than 2 seconds, but no recording without a voice.">
          <Switch id="shortens-pauses" checked={settings.shortens_pauses} onCheckedChange={(shortens_pauses) => changeSettings({ shortens_pauses })} />
        </SettingsRow>
        <SettingsRow htmlFor="evens-loudness" label="Make quiet speech louder" description="Off, they get the sound as it was recorded, and can miss quiet words.">
          <Switch id="evens-loudness" checked={settings.evens_loudness} onCheckedChange={(evens_loudness) => changeSettings({ evens_loudness })} />
        </SettingsRow>
      </SettingsGroup>

      <SettingsGroup title="Links">
        <SettingsRow htmlFor="allow-links" label="Let links control dictation" description="For launchers, scripts and the command line: meetily://record. Web pages can open links too.">
          <Switch id="allow-links" checked={settings.allow_links} onCheckedChange={(allow_links) => changeSettings({ allow_links, links_asked: true })} />
        </SettingsRow>
      </SettingsGroup>
      <CommandLineTool />
      <OtherPrograms />
    </>
  );
}

/** What is needed rarely. On Windows and Linux only the last group is there. */
export function OtherSettings() {
  const { overview } = useDictation();
  return (
    <div className="space-y-6">
      {!overview ? <DictationNotLoaded /> : overview.supported && <DictationExtras overview={overview} />}
      <BetaSettings />
    </div>
  );
}
