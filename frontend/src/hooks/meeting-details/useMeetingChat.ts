import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { toast } from 'sonner';

export interface ChatExchange {
  question: string;
  answer: string;
  model: string;
}

/** A question that Claude is answering, with the answer so far. */
type PendingQuestion = Pick<ChatExchange, 'question' | 'answer'>;

/** The saved chat of a meeting, see src-tauri/src/meeting_chat.rs. */
export function useMeetingChat(meetingId: string) {
  const [exchanges, setExchanges] = useState<ChatExchange[]>([]);
  const [pending, setPending] = useState<PendingQuestion | null>(null);

  const load = useCallback(async () => {
    try {
      const chat = await invoke<{ exchanges: ChatExchange[]; pending: PendingQuestion | null }>(
        'get_meeting_chat', { meetingId });
      setExchanges(chat.exchanges);
      setPending(chat.pending);
    } catch (error) {
      toast.error('Could not load the chat', { description: String(error) });
    }
  }, [meetingId]);

  useEffect(() => {
    void load();
    // An answer goes on while the meeting is closed, so it can belong to an earlier visit.
    const listening = listen<{ meeting_id: string; answer: string | null }>('meeting-chat', ({ payload }) => {
      if (payload.meeting_id !== meetingId) return;
      const { answer } = payload;
      if (answer === null) void load();
      else setPending((current) => current && { ...current, answer });
    });
    return () => { void listening.then((stop) => stop()); };
  }, [load, meetingId]);

  /** Resolves to whether the question was answered. */
  const ask = async (question: string, model: string): Promise<boolean> => {
    setPending({ question, answer: '' });
    try {
      return await invoke<boolean>('ask_meeting', { meetingId, question, model });
    } catch (error) {
      toast.error('Claude could not answer', { description: String(error) });
      return false;
    } finally {
      await load();
    }
  };

  const stop = () => invoke('stop_meeting_chat', { meetingId });

  const clear = async () => {
    try {
      await invoke('clear_meeting_chat', { meetingId });
    } catch (error) {
      toast.error('Could not delete the chat', { description: String(error) });
    }
    await load();
  };

  return { exchanges, pending, ask, stop, clear };
}
