import React, { useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { ConfirmationModal } from '@/components/ConfirmationModel/confirmation-modal';
import { PermissionCard } from '@/components/Dictation/PermissionCard';
import { ShortcutRow } from '@/components/Settings/ShortcutRow';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { SettingsError, SettingsGroup, SettingsLoading, SettingsRow } from '@/components/ui/settings-group';
import { Switch } from '@/components/ui/switch';
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs';
import { useDictation } from '@/contexts/DictationContext';
import { pauseAllShortcuts, useShortcutOwner } from '@/hooks/useShortcutOwner';
import type { DictationSettings as Settings } from '@/lib/dictation';

const LONE_KEYS = [
  ['off', 'Off'], ['MetaRight', 'Right Command'], ['AltRight', 'Right Option'], ['ControlRight', 'Right Control'], ['Fn', 'Fn'],
  ['Mouse3', 'Middle mouse button'], ['Mouse4', 'Mouse button 4'], ['Mouse5', 'Mouse button 5'],
];
const OTHER_SOUND_ABOUT: Record<Settings['other_sound'], string> = {
  pause: 'Music and videos stop while you speak, except during a recording. Calls go on.',
  muffle: 'As from behind a door, except during a recording. Needs the permission for system audio, as recordings do. Without it the Mac is only quieter.',
  mute: 'The Mac is silent while you speak, except during a recording.',
  lower: 'The Mac is quieter while you speak, except during a recording.',
  keep: 'Nothing changes while you speak.',
};
const KEEP = [['0', 'Forever'], ['1', '1 day'], ['7', '1 week'], ['14', '2 weeks'], ['30', '1 month'], ['182', '6 months'], ['365', '1 year']];

/** Superwhisper dictates with it, unless the user has changed it there */
const SUPERWHISPER_SHORTCUT = 'alt+Space';

export function DictationSettings() {
  const { overview, error, reload, changeSettings } = useDictation();
  const dictationOwner = useShortcutOwner('dictation');
  const nextModeOwner = useShortcutOwner('next-mode');
  const sendOwner = useShortcutOwner('send');
  /** While the slider moves */
  const [volume, setVolume] = useState<number | null>(null);
  /** Waits for a yes, because it deletes dictations */
  const [shorterDays, setShorterDays] = useState<number | null>(null);
  if (!overview) {
    return error
      ? <SettingsGroup><SettingsError message="Could not load the settings of dictation" error={error} onRetry={reload} /></SettingsGroup>
      : <SettingsLoading>Loading...</SettingsLoading>;
  }
  if (!overview.supported) return <SettingsGroup><SettingsRow label="Dictation needs macOS" /></SettingsGroup>;
  const { settings, trusted, sees_screen: seesScreen } = overview;

  const chooseSound = (choice: Partial<Settings>) => {
    changeSettings(choice);
    invoke('play_dictation_sound', { settings: { ...settings, ...choice } }).catch((reason) => console.error('Failed to play the sound:', reason));
  };
  const letDraw = async (draws: boolean) => {
    changeSettings({ draws });
    if (!draws) return;
    await invoke('ask_for_drawing_permission').catch((reason) => console.error('Failed to ask for the permission:', reason));
    await reload();
  };
  const drawingNeeds = !trusted ? 'Accessibility' : !seesScreen ? 'Screen & System Audio Recording' : null;
  const saveVolume = () => {
    if (volume === null) return;
    chooseSound({ volume });
    setVolume(null);
  };
  const keepDays = String(settings.keep_days ?? 0);
  const chooseKeepDays = (days: number) => {
    if (days > 0 && days < (settings.keep_days ?? Infinity)) setShorterDays(days);
    else changeSettings({ keep_days: days || null });
  };

  return (
    <div className="space-y-6">
      <PermissionCard />
      <SettingsGroup title="Shortcuts" footer="Return is not pressed in terminals and code editors if a language model has written the text.">
        <ShortcutRow
          id="dictation-shortcut" label="Dictate" description={`Tap to start and to stop, or hold while you speak.${settings.shortcut === SUPERWHISPER_SHORTCUT ? ' If Superwhisper runs too, change its keys or these.' : ''}`}
          value={settings.shortcut} defaultValue="alt+Space" onChange={(shortcut) => changeSettings({ shortcut })} ownerOf={dictationOwner} onListening={pauseAllShortcuts}
        />
        <SettingsRow
          htmlFor="push-to-talk" label="Extra key"
          description={trusted ? 'A single key or a mouse button that does the same.' : 'Works after you allow Meetily in Accessibility.'}
        >
          <Select value={settings.push_to_talk ?? 'off'} onValueChange={(key) => changeSettings({ push_to_talk: key === 'off' ? null : key })}>
            <SelectTrigger id="push-to-talk" className="w-48"><SelectValue /></SelectTrigger>
            <SelectContent>{LONE_KEYS.map(([id, name]) => <SelectItem key={id} value={id}>{name}</SelectItem>)}</SelectContent>
          </Select>
        </SettingsRow>
        <ShortcutRow
          id="change-mode" label="Next mode" description="Before a dictation or while you speak."
          value={settings.change_mode} defaultValue="alt+shift+KeyK" onChange={(change_mode) => changeSettings({ change_mode })} ownerOf={nextModeOwner} onListening={pauseAllShortcuts}
        />
        <ShortcutRow
          id="send" label="Insert and send" description={settings.auto_paste ? 'Ends a dictation, inserts the text and presses Return.' : 'Now it only copies, unless a mode inserts the text.'}
          value={settings.send} defaultValue={null} onChange={(send) => changeSettings({ send })} ownerOf={sendOwner} onListening={pauseAllShortcuts}
        />
        <SettingsRow
          htmlFor="draws" label="Draw on the screen"
          description={`Tap Left Shift twice to start, and hold it to draw while you speak. What you draw on comes into the text as a picture.${drawingNeeds ? ` Works after you allow Meetily in ${drawingNeeds}.` : ''}`}
        >
          <Switch id="draws" checked={settings.draws} onCheckedChange={letDraw} />
        </SettingsRow>
        <SettingsRow htmlFor="shift-sends" label="Hold Shift to send" description="Also presses Return if Shift is down when the text is inserted.">
          <Switch id="shift-sends" checked={settings.shift_sends} onCheckedChange={(shift_sends) => changeSettings({ shift_sends })} />
        </SettingsRow>
      </SettingsGroup>

      <SettingsGroup title="Sound">
        <SettingsRow label="Sound effects" description="At the start and at the end">
          <Tabs value={settings.effects} onValueChange={(effects) => chooseSound({ effects: effects as Settings['effects'] })}>
            <TabsList aria-label="Sound effects">
              <TabsTrigger value="soft">Soft</TabsTrigger>
              <TabsTrigger value="classic">Bell</TabsTrigger>
              <TabsTrigger value="mechanical">Click</TabsTrigger>
              <TabsTrigger value="off">Off</TabsTrigger>
            </TabsList>
          </Tabs>
        </SettingsRow>
        <SettingsRow label="Volume of the effects" htmlFor="effects-volume">
          <input
            id="effects-volume" type="range" min={0} max={100} value={Math.round((volume ?? settings.volume) * 100)} disabled={settings.effects === 'off'}
            onChange={(event) => setVolume(Number(event.target.value) / 100)} onPointerUp={saveVolume} onKeyUp={saveVolume} onBlur={saveVolume}
            className="w-48 accent-brand-bright disabled:opacity-40"
          />
        </SettingsRow>
        <SettingsRow label="Other sound" description={OTHER_SOUND_ABOUT[settings.other_sound]}>
          <Tabs value={settings.other_sound} onValueChange={(sound) => changeSettings({ other_sound: sound as Settings['other_sound'] })}>
            <TabsList aria-label="Other sound">
              <TabsTrigger value="pause">Pause</TabsTrigger>
              <TabsTrigger value="muffle">Muffle</TabsTrigger>
              <TabsTrigger value="lower">Lower</TabsTrigger>
              <TabsTrigger value="mute">Mute</TabsTrigger>
              <TabsTrigger value="keep">Keep</TabsTrigger>
            </TabsList>
          </Tabs>
        </SettingsRow>
      </SettingsGroup>

      <SettingsGroup title="Text">
        <SettingsRow htmlFor="auto-paste" label="Insert where the cursor is" description="Otherwise the text is only copied.">
          <Switch id="auto-paste" checked={settings.auto_paste} onCheckedChange={(auto_paste) => changeSettings({ auto_paste })} />
        </SettingsRow>
        <SettingsRow htmlFor="types-text" label="Type instead of pasting" description="For programs that take no paste. Slower, and the clipboard is not used.">
          <Switch id="types-text" checked={settings.types_text} disabled={!settings.auto_paste} onCheckedChange={(types_text) => changeSettings({ types_text })} />
        </SettingsRow>
        <SettingsRow htmlFor="keep-clipboard" label="Keep what I have copied" description="The clipboard gets its content back after the text was inserted.">
          <Switch id="keep-clipboard" checked={settings.keep_clipboard} disabled={!settings.auto_paste || settings.types_text} onCheckedChange={(keep_clipboard) => changeSettings({ keep_clipboard })} />
        </SettingsRow>
        <SettingsRow htmlFor="clipboard-history" label="Show dictations to clipboard managers">
          <Switch id="clipboard-history" checked={settings.clipboard_history} onCheckedChange={(clipboard_history) => changeSettings({ clipboard_history })} />
        </SettingsRow>
        <SettingsRow htmlFor="allow-links" label="Let links control dictation" description="For launchers and scripts: meetily://record. Web pages can open links too.">
          <Switch id="allow-links" checked={settings.allow_links} onCheckedChange={(allow_links) => changeSettings({ allow_links })} />
        </SettingsRow>
        <SettingsRow htmlFor="keep-days" label="Keep dictations" description="Older ones are deleted with their sound. Meetings stay.">
          <Select value={keepDays} onValueChange={(days) => chooseKeepDays(Number(days))}>
            <SelectTrigger id="keep-days" className="w-48"><SelectValue /></SelectTrigger>
            <SelectContent>{KEEP.map(([days, name]) => <SelectItem key={days} value={days}>{name}</SelectItem>)}</SelectContent>
          </Select>
        </SettingsRow>
      </SettingsGroup>
      <ConfirmationModal
        isOpen={shorterDays !== null} onCancel={() => setShorterDays(null)}
        onConfirm={() => { changeSettings({ keep_days: shorterDays }); setShorterDays(null); }}
        text={`Dictations older than ${KEEP.find(([days]) => days === String(shorterDays))?.[1] ?? ''} will be deleted now, with their sound. This cannot be undone.`}
      />
    </div>
  );
}
