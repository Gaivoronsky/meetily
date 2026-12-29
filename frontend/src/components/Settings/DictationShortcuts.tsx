import React from 'react';
import { DictationNotLoaded } from '@/components/Settings/DictationNotLoaded';
import { ShortcutRow } from '@/components/Settings/ShortcutRow';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { SettingsGroup, SettingsRow } from '@/components/ui/settings-group';
import { useDictation } from '@/contexts/DictationContext';
import { pauseAllShortcuts, useShortcutOwner } from '@/hooks/useShortcutOwner';
import { WITHOUT_RETURN } from '@/lib/dictation';
import { DOUBLE_KEYS, isTwice, MOUSE_BUTTONS, shortcutName, SINGLE_KEYS } from '@/lib/shortcut';

/** Superwhisper dictates with it, unless the user has changed it there */
const SUPERWHISPER_SHORTCUT = 'alt+Space';

interface LoneKeySelectProps {
  id: string;
  value: string | null;
  keys: string[];
  onChange: (key: string | null) => void;
  /** Keys that something else needs are named, but cannot be chosen */
  ownerOf?: (key: string) => string | null;
}

/** A list of keys that work alone */
function LoneKeySelect({ id, value, keys, onChange, ownerOf }: LoneKeySelectProps) {
  return (
    <Select value={value ?? 'off'} onValueChange={(key) => onChange(key === 'off' ? null : key)}>
      <SelectTrigger id={id} className="w-48"><SelectValue /></SelectTrigger>
      <SelectContent>
        <SelectItem value="off">Off</SelectItem>
        {keys.map((key) => {
          const owner = ownerOf?.(key);
          return <SelectItem key={key} value={key} disabled={Boolean(owner)}>{shortcutName(key)}{owner && ` (already used by ${owner})`}</SelectItem>;
        })}
      </SelectContent>
    </Select>
  );
}

/** The keys that start, end and send a dictation. Those of a mode are in the mode. */
export function DictationShortcuts() {
  const { overview, changeSettings } = useDictation();
  const dictationOwner = useShortcutOwner('dictation');
  const nextModeOwner = useShortcutOwner('next-mode');
  const sendOwner = useShortcutOwner('send');
  const cancelOwner = useShortcutOwner('cancel');
  const extraKeyOwner = useShortcutOwner('push-to-talk');
  const toggleKeyOwner = useShortcutOwner('toggle-key');
  const sendKeyOwner = useShortcutOwner('send-key');
  if (!overview) return <DictationNotLoaded />;
  const { settings, trusted } = overview;
  const needsTrust = 'Works after you allow Meetily in Accessibility.';
  const toggle = settings.toggle_key ?? null;
  /** Which of the extra keys starts and stops with a tap */
  const tapped = toggle ?? settings.push_to_talk;
  const sharesKey = tapped !== null && settings.send_key === `${tapped}*2`;

  return (
    <SettingsGroup title="Dictation" footer={WITHOUT_RETURN}>
      <ShortcutRow
        id="dictation-shortcut" label="Dictate" description={`Tap to start and to stop, or hold while you speak.${settings.shortcut === SUPERWHISPER_SHORTCUT ? ' If Superwhisper runs too, change its keys or these.' : ''}`}
        value={settings.shortcut} defaultValue="alt+Space" onChange={(shortcut) => changeSettings({ shortcut })} ownerOf={dictationOwner} onListening={pauseAllShortcuts}
      />
      <SettingsRow
        htmlFor="push-to-talk" label="Extra key"
        description={!trusted ? needsTrust : toggle ? 'Speak while you hold it. A short tap does nothing.' : 'A single key that does the same.'}
      >
        <LoneKeySelect
          id="push-to-talk" value={settings.push_to_talk} keys={[...SINGLE_KEYS, ...DOUBLE_KEYS]} onChange={(push_to_talk) => changeSettings({ push_to_talk })}
          // One tap of the other key would already start
          ownerOf={(key) => extraKeyOwner(key) ?? (key === `${toggle}*2` ? 'dictation' : null)}
        />
      </SettingsRow>
      <SettingsRow
        htmlFor="toggle-key" label="Extra key to start and stop"
        description={!trusted ? needsTrust
          : !toggle ? 'With it, the extra key only talks while you hold it. It can be the same key, pressed twice.'
            : isTwice(toggle) ? 'Two presses start a dictation without holding a key, and two more end it.'
              : 'One tap starts a dictation, and the next one ends it.'}
      >
        <LoneKeySelect
          id="toggle-key" value={toggle} keys={[...SINGLE_KEYS, ...DOUBLE_KEYS]} onChange={(toggle_key) => changeSettings({ toggle_key })}
          ownerOf={(key) => toggleKeyOwner(key) ?? (settings.push_to_talk === `${key}*2` ? 'dictation' : null)}
        />
      </SettingsRow>
      <SettingsRow
        htmlFor="mouse-button" label="Mouse button"
        description={trusted ? 'Does the same. Other programs still get the click.' : needsTrust}
      >
        <LoneKeySelect id="mouse-button" value={settings.mouse_button} keys={MOUSE_BUTTONS} onChange={(mouse_button) => changeSettings({ mouse_button })} />
      </SettingsRow>
      <ShortcutRow
        id="change-mode" label="Next mode" description={`Before a dictation or while you speak.${settings.change_mode?.includes('+') ? ' While the keys are held, arrows and numbers choose too.' : ''}`}
        value={settings.change_mode} defaultValue="alt+shift+KeyK" onChange={(change_mode) => changeSettings({ change_mode })} ownerOf={nextModeOwner} onListening={pauseAllShortcuts}
      />
      <ShortcutRow
        id="send" label="Insert and send" description={settings.auto_paste ? 'Ends a dictation, inserts the text and presses Return.' : 'Now it only copies, unless a mode inserts the text. See “Insert where the cursor is” in Settings > Text input.'}
        value={settings.send} defaultValue={null} onChange={(send) => changeSettings({ send })} ownerOf={sendOwner} onListening={pauseAllShortcuts}
      />
      <SettingsRow
        htmlFor="send-key" label="Extra key to insert and send"
        description={!trusted ? needsTrust : sharesKey
          ? 'One press ends the dictation a moment later now, because a second one may follow.'
          : 'Two presses of a single key while you speak.'}
      >
        <LoneKeySelect id="send-key" value={settings.send_key} keys={DOUBLE_KEYS} ownerOf={sendKeyOwner} onChange={(send_key) => changeSettings({ send_key })} />
      </SettingsRow>
      <ShortcutRow
        id="cancel" label="Cancel" description="Ends a dictation without a text. After 30 seconds you are asked first."
        value={settings.cancel} defaultValue="Escape" onChange={(cancel) => changeSettings({ cancel })} ownerOf={cancelOwner} onListening={pauseAllShortcuts}
      />
    </SettingsGroup>
  );
}
