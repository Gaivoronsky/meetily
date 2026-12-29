import React, { useState } from 'react';
import { Accessibility, Keyboard, Sparkles } from 'lucide-react';
import { askForAccessibility } from '@/components/Dictation/PermissionCard';
import { TryIt } from '@/components/Dictation/TryIt';
import { Switch } from '@/components/ui/switch';
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs';
import { useDictation } from '@/contexts/DictationContext';
import { newMode, type DictationModes } from '@/lib/dictation';
import { useShortcutOwner } from '@/hooks/useShortcutOwner';
import { shortcutKeycaps, shortcutName, SINGLE_KEYS } from '@/lib/shortcut';
import { MainButton, OnboardingContainer } from '../OnboardingContainer';
import { OnboardingRow, PermissionRow } from '../shared';

const NO_KEY = 'off';

/** The mode that this step can add. The first one stays, so that both can be used */
const CLEANER = 'message';
/** Not to somebody who has own modes already. One of them can be this one from an earlier setup, and it may be changed since */
const canClean = ({ modes }: DictationModes) => modes.length === 1 && modes[0].preset === 'voice_to_text' && modes[0].id !== CLEANER;

/** The setup is already completed here, so everything can be left out. `languageModel`: one that is ready, if there is any. */
export function DictationStep({ languageModel = null }: { languageModel?: string | null }) {
  const { overview, reload, changeSettings, changeModes } = useDictation();
  const [isAsking, setIsAsking] = useState(false);
  /** The setup can come a second time, and then there can be a key that starts and stops */
  const ownerOf = useShortcutOwner('push-to-talk');
  const ask = async () => {
    setIsAsking(true);
    await askForAccessibility();
    await reload();
    setIsAsking(false);
  };
  /** Only what was added here is taken away again */
  const [isAdded, setIsAdded] = useState(false);
  const cleanUp = (isOn: boolean) => {
    setIsAdded(true);
    void changeModes(({ active, modes }) => {
      const others = modes.filter(({ id }) => id !== CLEANER);
      return isOn && languageModel
        ? { active: CLEANER, modes: [...others, { ...newMode('message', CLEANER), language_model: languageModel }] }
        : { active: active === CLEANER ? others[0].id : active, modes: others };
    });
  };

  return (
    <OnboardingContainer
      step={5}
      title="Dictate into any program"
      description="Your words appear where the cursor is. All of this is also in Settings > Shortcuts, for later."
      footer={<MainButton onClick={() => window.location.reload()}>Finish setup</MainButton>}
    >
      {overview?.supported && (
        <>
          <PermissionRow
            icon={Accessibility}
            title="Accessibility"
            description="Lets Meetily insert your words. Until then they are copied."
            status={overview.trusted ? 'authorized' : 'not_determined'}
            isPending={isAsking}
            disabled={isAsking}
            onAction={ask}
          />
          <OnboardingRow
            icon={Keyboard}
            title="A key to speak with"
            description={`${overview.settings.toggle_key ? 'Speak while you hold it. A short tap does nothing.' : 'Hold it while you speak, or tap it to start and to stop.'}${overview.trusted ? '' : ' Works after you allow Accessibility.'}`}
          />
          {/* Only offered: no key is set before the user chooses one */}
          <Tabs className="pb-4 pl-10" value={overview.settings.push_to_talk ?? NO_KEY} onValueChange={(key) => changeSettings({ push_to_talk: key === NO_KEY ? null : key })}>
            <TabsList aria-label="A key to speak with">
              <TabsTrigger value={NO_KEY}>None</TabsTrigger>
              {SINGLE_KEYS.map((key) => <TabsTrigger key={key} value={key} aria-label={shortcutName(key)} disabled={ownerOf(key) !== null}>{shortcutKeycaps(key)[0]}</TabsTrigger>)}
            </TabsList>
          </Tabs>
          {languageModel && (isAdded || canClean(overview.modes)) && (
            <OnboardingRow
              icon={Sparkles}
              title="Clean up what I say"
              description={`Removes filler words and corrects the grammar. ${languageModel.includes('/')
                ? 'The model for this runs on this computer.'
                : 'For this your words are sent to Anthropic through your Claude account, and count toward its limits.'}`}
            >
              <Switch aria-label="Clean up what I say" checked={overview.modes.active === CLEANER} onCheckedChange={cleanUp} />
            </OnboardingRow>
          )}
          <TryIt className="border-t border-line pt-4" />
          {!overview.settings.shows_in_dock && (
            <p className="text-sm text-ink-muted">Meetily stays in the menu bar and not in the Dock. You find its window there, or if you open Meetily again.</p>
          )}
        </>
      )}
    </OnboardingContainer>
  );
}
