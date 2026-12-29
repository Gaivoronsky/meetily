"use client"

import { SettingsGroup, SettingsRow } from "@/components/ui/settings-group"
import { Switch } from "@/components/ui/switch"
import { useConfig } from "@/contexts/ConfigContext"
import {
  BetaFeatureKey,
  BETA_FEATURE_NAMES,
  BETA_FEATURE_DESCRIPTIONS
} from "@/types/betaFeatures"

export function BetaSettings() {
  const { betaFeatures, toggleBetaFeature } = useConfig();

  // Define feature order for display (allows custom ordering)
  const featureOrder: BetaFeatureKey[] = ['importAndRetranscribe'];

  return (
    <SettingsGroup title="Beta" footer="Still being tested, so there may be problems. A feature that is off is hidden; your meetings stay as they are.">
      {featureOrder.map((featureKey) => (
        <SettingsRow
          key={featureKey}
          htmlFor={featureKey}
          label={BETA_FEATURE_NAMES[featureKey]}
          description={BETA_FEATURE_DESCRIPTIONS[featureKey]}
        >
          <Switch
            id={featureKey}
            checked={betaFeatures[featureKey]}
            onCheckedChange={(checked) => toggleBetaFeature(featureKey, checked)}
          />
        </SettingsRow>
      ))}
    </SettingsGroup>
  );
}
