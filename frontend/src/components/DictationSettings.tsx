import React, { useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { ConfirmationModal } from '@/components/ConfirmationModel/confirmation-modal';
import { MicrophoneSettings } from '@/components/Dictation/MicrophoneSettings';
import { PermissionCard } from '@/components/Dictation/PermissionCard';
import { ShortcutRow } from '@/components/Settings/ShortcutRow';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { SettingsError, SettingsGroup, SettingsLoading, SettingsRow } from '@/components/ui/settings-group';
import { Switch } from '@/components/ui/switch';
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs';
import { useDictation } from '@/contexts/DictationContext';
import { pauseAllShortcuts, useShortcutOwner } from '@/hooks/useShortcutOwner';
import type { DictationSettings as Settings } from '@/lib/dictation';

const TWICE = [['MetaRight*2', 'Right Command twice'], ['AltRight*2', 'Right Option twice'], ['ControlRight*2', 'Right Control twice'], ['ShiftRight*2', 'Right Shift twice'], ['Fn*2', 'Fn twice']];
const LONE_KEYS = [
  ['off', 'Off'], ['MetaRight', 'Right Command'], ['AltRight', 'Right Option'], ['ControlRight', 'Right Control'], ['Fn', 'Fn'], ...TWICE,
  ['Mouse3', 'Middle mouse button'], ['Mouse4', 'Mouse button 4'], ['Mouse5', 'Mouse button 5'],
];
const OTHER_SOUND_ABOUT: Record<Settings['other_sound'], string> = {
  pause: 'Music and videos stop while you speak, except during a recording. Calls go on.',
  muffle: 'As from behind a door, except during a recording. Needs the permission for system audio, as recordings do. Without it the Mac is only quieter.',
  mute: 'The Mac is silent while you speak, except during a recording.',
  lower: 'The Mac is quieter while you speak, except during a recording.',
  keep: 'Nothing changes while you speak.',
};
/** Seconds */
const KEEP_MODEL = [['10', '10 seconds'], ['60', '1 minute'], ['300', '5 minutes'], ['900', '15 minutes'], ['3600', '1 hour']];
const KEEP = [['0', 'Forever'], ['1', '1 day'], ['7', '1 week'], ['14', '2 weeks'], ['30', '1 month'], ['182', '6 months'], ['365', '1 year']];

/** Superwhisper dictates with it, unless the user has changed it there */
const SUPERWHISPER_SHORTCUT = 'alt+Space';

export function DictationSettings() {
  const { overview, error, reload, changeSettings } = useDictation();
  const dictationOwner = useShortcutOwner('dictation');
  const nextModeOwner = useShortcutOwner('next-mode');
  const sendOwner = useShortcutOwner('send');
  const cancelOwner = useShortcutOwner('cancel');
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
      <SettingsGroup title="Shortcuts" footer="Return is not pressed in terminals and code editors if a language model has written the text, or if it has the sound of the Mac.">
        <ShortcutRow
          id="dictation-shortcut" label="Dictate" description={`Tap to start and to stop, or hold while you speak.${settings.shortcut === SUPERWHISPER_SHORTCUT ? ' If Superwhisper runs too, change its keys or these.' : ''}`}
          value={settings.shortcut} defaultValue="alt+Space" onChange={(shortcut) => changeSettings({ shortcut })} ownerOf={dictationOwner} onListening={pauseAllShortcuts}
        />
        <SettingsRow
          htmlFor="push-to-talk" label="Extra key"
          description={trusted ? 'A single key or a mouse button that does the same.' : 'Works after you allow Meetily in Accessibility.'}
        >
          <Select value={settings.push_to_talk ?? 'off'} onValueChange={(key) => changeSettings({
              push_to_talk: key === 'off' ? null : key,
              ...(settings.send_key?.replace('*2', '') === key.replace('*2', '') && { send_key: null }),
            })}>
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
          htmlFor="send-key" label="Extra key to insert and send"
          description={trusted ? 'Two presses of a single key while you speak.' : 'Works after you allow Meetily in Accessibility.'}
        >
          <Select value={settings.send_key ?? 'off'} onValueChange={(key) => changeSettings({ send_key: key === 'off' ? null : key })}>
            <SelectTrigger id="send-key" className="w-48"><SelectValue /></SelectTrigger>
            <SelectContent>
              <SelectItem value="off">Off</SelectItem>
              {/* The first press would already end the dictation if it is the other extra key */}
              {TWICE.filter(([id]) => id.replace('*2', '') !== settings.push_to_talk?.replace('*2', '')).map(([id, name]) => <SelectItem key={id} value={id}>{name}</SelectItem>)}
            </SelectContent>
          </Select>
        </SettingsRow>
        <ShortcutRow
          id="cancel" label="Cancel" description="Ends a dictation without a text. After 30 seconds you are asked first."
          value={settings.cancel} defaultValue="Escape" onChange={(cancel) => changeSettings({ cancel })} ownerOf={cancelOwner} onListening={pauseAllShortcuts}
        />
        <SettingsRow htmlFor="menu-bar-dictates" label="Dictate with a click in the menu bar" description="The right mouse button opens the menu then.">
          <Switch id="menu-bar-dictates" checked={settings.menu_bar_dictates} onCheckedChange={(menu_bar_dictates) => changeSettings({ menu_bar_dictates })} />
        </SettingsRow>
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

      <MicrophoneSettings settings={settings} onChange={changeSettings} />

      <SettingsGroup title="Text">
        <SettingsRow htmlFor="auto-paste" label="Insert where the cursor is" description="Otherwise the text is only copied.">
          <Switch id="auto-paste" checked={settings.auto_paste} onCheckedChange={(auto_paste) => changeSettings({ auto_paste })} />
        </SettingsRow>
        <SettingsRow htmlFor="types-text" label="Type instead of pasting" description="For programs that take no paste. Slower, and the clipboard is not used.">
          <Switch id="types-text" checked={settings.types_text} disabled={!settings.auto_paste} onCheckedChange={(types_text) => changeSettings({ types_text })} />
        </SettingsRow>
        <SettingsRow htmlFor="window-stays" label="Keep the window open" description="It shows the text after a dictation until you close it.">
          <Switch id="window-stays" checked={settings.window_stays} onCheckedChange={(window_stays) => changeSettings({ window_stays })} />
        </SettingsRow>
        <SettingsRow htmlFor="keep-clipboard" label="Keep what I have copied" description="The clipboard gets its content back after the text was inserted.">
          <Switch id="keep-clipboard" checked={settings.keep_clipboard} disabled={!settings.auto_paste || settings.types_text} onCheckedChange={(keep_clipboard) => changeSettings({ keep_clipboard })} />
        </SettingsRow>
        <SettingsRow htmlFor="clipboard-history" label="Show dictations to clipboard managers">
          <Switch id="clipboard-history" checked={settings.clipboard_history} onCheckedChange={(clipboard_history) => changeSettings({ clipboard_history })} />
        </SettingsRow>
        <SettingsRow htmlFor="allow-links" label="Let links control dictation" description="For launchers, scripts and the command line: meetily://record. Web pages can open links too.">
          <Switch id="allow-links" checked={settings.allow_links} onCheckedChange={(allow_links) => changeSettings({ allow_links })} />
        </SettingsRow>
        <SettingsRow htmlFor="keep-model" label="Keep the model ready" description="A loaded model answers faster, and needs memory.">
          <Select value={String(settings.keep_model_seconds)} onValueChange={(seconds) => changeSettings({ keep_model_seconds: Number(seconds) })}>
            <SelectTrigger id="keep-model" className="w-48"><SelectValue /></SelectTrigger>
            <SelectContent>{KEEP_MODEL.map(([seconds, name]) => <SelectItem key={seconds} value={seconds}>{name}</SelectItem>)}</SelectContent>
          </Select>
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
