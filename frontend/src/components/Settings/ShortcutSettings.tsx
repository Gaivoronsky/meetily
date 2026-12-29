import React from 'react';
import { PermissionCard } from '@/components/Dictation/PermissionCard';
import { AnswerShortcut } from '@/components/Settings/AnswerShortcut';
import { DictationShortcuts } from '@/components/Settings/DictationShortcuts';
import { RecordingShortcut } from '@/components/Settings/RecordingShortcut';

/** All keys of Meetily, except those of the modes */
export function ShortcutSettings() {
  return (
    <div className="space-y-6">
      <PermissionCard />
      <DictationShortcuts />
      <RecordingShortcut />
      <AnswerShortcut />
    </div>
  );
}
