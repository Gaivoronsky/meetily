import { useState, useEffect, useCallback, useRef } from 'react';
import { listen } from '@tauri-apps/api/event';
import { toast } from 'sonner';
import { TranscriptModelProps } from '@/components/TranscriptSettings';
import { useRecordingState } from '@/contexts/RecordingStateContext';
import { asSentence } from '@/lib/messages';
import type { TranscriptionErrorPayload } from '@/services/transcriptService';

export type ModalType = 'languageSettings' | 'modelSelector';

interface UseModalStateReturn {
  modals: Record<ModalType, boolean>;
  showModal: (name: ModalType) => void;
  hideModal: (name: ModalType) => void;
}

/**
 * The dialogs of the home page. The model selector also opens when transcription fails because of
 * the model, and closes when the selected model has been downloaded.
 */
export function useModalState(transcriptModelConfig?: TranscriptModelProps): UseModalStateReturn {
  const [modals, setModals] = useState({ languageSettings: false, modelSelector: false });

  const showModal = useCallback((name: ModalType) => {
    setModals(prev => ({ ...prev, [name]: true }));
  }, []);

  const hideModal = useCallback((name: ModalType) => {
    setModals(prev => ({ ...prev, [name]: false }));
  }, []);

  const { isActive, isStopping } = useRecordingState();
  // After a stop the phrases that still wait are transcribed
  const isListening = useRef(false);
  isListening.current = isActive && !isStopping;

  // Only told: Rust goes on recording when a phrase, or all of them, cannot be transcribed
  useEffect(() => {
    const listening = listen<TranscriptionErrorPayload>('transcription-error', ({ payload }) => {
      if (payload.actionable) {
        // This is a model-related error that requires user action
        showModal('modelSelector');
      } else if (payload.phase !== 'startup') {
        // Home shows itself why a recording did not start. The same problem can come with every phrase
        const reason = asSentence(payload.userMessage);
        toast.error('Could not transcribe a phrase', {
          id: 'transcription-problem', description: isListening.current ? `${reason} The recording goes on.` : reason, duration: 10_000,
        });
      }
    });
    return () => { void listening.then((stop) => stop()); };
  }, [showModal]);

  const awaitedModel = modals.modelSelector && transcriptModelConfig?.provider === 'localWhisper'
    ? transcriptModelConfig.model
    : null;
  useEffect(() => {
    if (!awaitedModel) return;
    const listening = listen<{ modelName: string }>('model-download-complete', ({ payload }) => {
      if (payload.modelName !== awaitedModel) return;
      setTimeout(() => hideModal('modelSelector'), 1500);
    });
    return () => { void listening.then((stop) => stop()); };
  }, [awaitedModel, hideModal]);

  return { modals, showModal, hideModal };
}
