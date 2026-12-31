import { useState, useEffect, useCallback } from 'react';
import { listen } from '@tauri-apps/api/event';
import { toast } from 'sonner';
import { TranscriptModelProps } from '@/components/TranscriptSettings';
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

  // Only told: Rust goes on recording when a phrase, or all of them, cannot be transcribed
  useEffect(() => {
    const listening = listen<TranscriptionErrorPayload>('transcription-error', ({ payload }) => {
      if (payload.actionable) {
        // This is a model-related error that requires user action
        showModal('modelSelector');
      } else {
        toast.error('Transcription problem', { description: payload.userMessage, duration: 5000 });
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
      toast.success('Model ready! Closing window...', { duration: 1500 });
      setTimeout(() => hideModal('modelSelector'), 1500);
    });
    return () => { void listening.then((stop) => stop()); };
  }, [awaitedModel, hideModal]);

  return { modals, showModal, hideModal };
}
