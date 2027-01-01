import React, { useEffect, useState } from 'react';
import { toast } from 'sonner';
import { ConfirmationModal } from '@/components/ConfirmationModel/confirmation-modal';
import { Button } from '@/components/ui/button';
import { SettingsRow } from '@/components/ui/settings-group';
import { Switch } from '@/components/ui/switch';
import { useSingleAnswer } from '@/hooks/useSingleAnswer';
import { useVoices } from '@/hooks/useVoices';
import { asMessage } from '@/lib/messages';
import { errorText } from '@/lib/utils';
import { VoicesAPI } from '@/lib/voices';

/** Whether people get their names by their voice, see src-tauri/src/voices/recognition.rs */
export function PeopleByVoiceRow({ isOn, onChange }: { isOn: boolean; onChange: (isOn: boolean) => void }) {
  return (
    <SettingsRow
      htmlFor="recognize-people" label="Recognize people by voice"
      description="Whenever the speakers of a meeting are identified. Only people whose voice you have saved."
    >
      <Switch id="recognize-people" aria-describedby="recognize-people-about" checked={isOn} onCheckedChange={onChange} />
    </SettingsRow>
  );
}

/** Nothing as long as there are no voices */
export function DeleteVoicesRow() {
  const hasVoices = (useVoices() ?? []).length > 0;
  /** The number is another one each time */
  const [question, setQuestion] = useState({ number: 0, isOpen: false });
  const { isBusy, answer } = useSingleAnswer();
  const close = () => setQuestion(({ number }) => ({ number, isOpen: false }));
  // Otherwise it would ask again by itself with the next voice
  useEffect(() => { if (!hasVoices) close(); }, [hasVoices]);

  const removeAll = async () => {
    const isDone = await answer(question.number, async () => {
      try {
        await VoicesAPI.removeAll();
        return true;
      } catch (error) {
        toast.error(...asMessage(errorText(error)));
        return false;
      }
    });
    if (!isDone) return;
    toast.success('All voices are deleted');
    close();
  };

  return (
    <>
      {hasVoices && (
        <SettingsRow label="Delete all voices">
          <Button variant="outline" aria-label="Delete all voices" onClick={() => setQuestion(({ number }) => ({ number: number + 1, isOpen: true }))}>Delete...</Button>
        </SettingsRow>
      )}
      <ConfirmationModal
        isOpen={question.isOpen} isBusy={isBusy} title="Delete all voices?" onCancel={close} onConfirm={() => void removeAll()}
        text="People and names stay. Copies of the data, for example of Time Machine, keep the voices."
      />
    </>
  );
}
