import React, { useState } from 'react';
import { Accessibility, Keyboard } from 'lucide-react';
import { askForAccessibility } from '@/components/Dictation/PermissionCard';
import { TryIt } from '@/components/Dictation/TryIt';
import { Switch } from '@/components/ui/switch';
import { useDictation } from '@/contexts/DictationContext';
import { shortcutName } from '@/lib/shortcut';
import { MainButton, OnboardingContainer } from '../OnboardingContainer';
import { OnboardingRow, PermissionRow } from '../shared';

/** Only offered: it is set when the user turns it on */
const OFFERED_KEY = 'MetaRight';

/** The setup is already completed here, so everything can be left out. */
export function DictationStep() {
  const { overview, reload, changeSettings } = useDictation();
  const [isAsking, setIsAsking] = useState(false);
  const ask = async () => {
    setIsAsking(true);
    await askForAccessibility();
    await reload();
    setIsAsking(false);
  };
  const chosenKey = overview?.settings.push_to_talk ?? null;
  const title = `Speak with ${shortcutName(chosenKey ?? OFFERED_KEY)}`;

  return (
    <OnboardingContainer
      step={5}
      title="Dictate into any program"
      description="Your words appear where the cursor is. All of this is also in Settings > Dictation, for later."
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
            title={title}
            description={`Hold it while you speak, or tap it to start and to stop.${overview.trusted ? '' : ' Works after you allow Accessibility.'}`}
          >
            <Switch aria-label={title} checked={chosenKey !== null} onCheckedChange={(isOn) => changeSettings({ push_to_talk: isOn ? OFFERED_KEY : null })} />
          </OnboardingRow>
          <TryIt className="border-t border-line pt-4" />
        </>
      )}
    </OnboardingContainer>
  );
}
