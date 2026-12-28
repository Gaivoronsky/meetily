import { LanguageSelection } from '@/components/LanguageSelection';
import { TranscriptSettings } from '@/components/TranscriptSettings';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { useConfig } from '@/contexts/ConfigContext';
import { useRecordingState } from '@/contexts/RecordingStateContext';
import { useSettings } from '@/contexts/SettingsContext';
import type { ModalType } from '@/hooks/useModalState';

interface SettingsModalsProps {
  modals: Record<ModalType, boolean>;
  onClose: (name: ModalType) => void;
}

/** The dialogs of the home page: the language, and the model if a recording cannot start without one. */
export function SettingsModals({ modals, onClose }: SettingsModalsProps) {
  const {
    selectedLanguage,
    setSelectedLanguage,
    transcriptModelConfig,
    setTranscriptModelConfig,
  } = useConfig();
  const { isRecording } = useRecordingState();
  const { openSettings } = useSettings();

  return (
    <>
      <Dialog open={modals.languageSettings} onOpenChange={(open) => { if (!open) onClose('languageSettings'); }}>
        <DialogContent className="max-w-md">
          <DialogHeader>
            <DialogTitle>Language</DialogTitle>
            <DialogDescription>
              {isRecording ? 'The language can be changed after the recording.' : 'What people speak in your meetings.'}
            </DialogDescription>
          </DialogHeader>
          <LanguageSelection
            selectedLanguage={selectedLanguage}
            onLanguageChange={setSelectedLanguage}
            disabled={isRecording}
            provider={transcriptModelConfig.provider}
            model={transcriptModelConfig.model}
          />
          <DialogFooter>
            <Button
              variant="ghost" className="mr-auto"
              onClick={() => {
                onClose('languageSettings');
                openSettings('transcription');
              }}
            >
              Change model
            </Button>
            <Button onClick={() => onClose('languageSettings')}>Done</Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <Dialog open={modals.modelSelector} onOpenChange={(open) => { if (!open) onClose('modelSelector'); }}>
        <DialogContent className="flex max-w-2xl flex-col">
          <DialogHeader>
            <DialogTitle>Speech recognition setup required</DialogTitle>
            <DialogDescription>A recording needs a working model. Download or choose one, then start again.</DialogDescription>
          </DialogHeader>
          <div className="-mx-5 min-h-0 flex-1 overflow-y-auto px-5">
            <TranscriptSettings
              transcriptModelConfig={transcriptModelConfig}
              setTranscriptModelConfig={setTranscriptModelConfig}
              onModelSelect={() => onClose('modelSelector')}
            />
          </div>
          <DialogFooter>
            <Button variant="secondary" onClick={() => onClose('modelSelector')}>Cancel</Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </>
  );
}
