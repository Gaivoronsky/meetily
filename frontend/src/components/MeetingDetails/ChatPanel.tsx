import React, { useEffect, useRef, useState } from 'react';
import { Send, Square, Trash2 } from 'lucide-react';
import ReactMarkdown from 'react-markdown';
import remarkGfm from 'remark-gfm';
import { ClaudeModelSelect } from '@/components/ClaudeModelSelect';
import { ConfirmationModal } from '@/components/ConfirmationModel/confirmation-modal';
import { Listener } from '@/components/Listener';
import { Button } from '@/components/ui/button';
import { Textarea } from '@/components/ui/textarea';
import { useMeetingChat } from '@/hooks/meeting-details/useMeetingChat';

function Exchange({ question, children }: { question: string; children: React.ReactNode }) {
  return (
    <div className="space-y-3">
      <div className="ml-auto w-fit max-w-[85%] whitespace-pre-wrap break-words rounded-lg bg-clay-50 px-3 py-2 text-sm">
        {question}
      </div>
      {children}
    </div>
  );
}

function Answer({ text }: { text: string }) {
  return (
    <div className="prose prose-sm max-w-none break-words">
      {/* Words from the meeting must not make the app load a picture or open a page */}
      <ReactMarkdown remarkPlugins={[remarkGfm]} disallowedElements={['img', 'a']} unwrapDisallowed>
        {text}
      </ReactMarkdown>
    </div>
  );
}

interface ChatPanelProps {
  meetingId: string;
  /** Claude model from the settings */
  defaultModel: string;
  /** The panel keeps its state while another tab is shown */
  isOpen: boolean;
}

/** Questions to Claude about the open meeting. */
export function ChatPanel({ meetingId, defaultModel, isOpen }: ChatPanelProps) {
  const { exchanges, pending, ask, stop, clear } = useMeetingChat(meetingId);
  const [question, setQuestion] = useState('');
  const [chosenModel, setChosenModel] = useState<string | null>(null);
  const [isDeleting, setIsDeleting] = useState(false);
  const listRef = useRef<HTMLDivElement>(null);

  const scrollToEnd = () => {
    if (listRef.current) listRef.current.scrollTop = listRef.current.scrollHeight;
  };
  useEffect(scrollToEnd, [isOpen]);
  useEffect(() => { if (pending?.question) scrollToEnd(); }, [pending?.question]);
  // Follow the answer, unless the user scrolled up to read
  useEffect(() => {
    const list = listRef.current;
    if (list && list.scrollHeight - list.scrollTop - list.clientHeight < 150) scrollToEnd();
  }, [pending?.answer, exchanges.length]);

  const send = async () => {
    const asked = question.trim();
    if (!asked || pending) return;
    setQuestion('');
    const isAnswered = await ask(asked, chosenModel ?? defaultModel);
    // Not to be typed again, unless there is already another question
    if (!isAnswered) setQuestion((current) => current || asked);
  };

  return (
    <div className="flex h-full min-h-0 flex-col bg-white">
      <div ref={listRef} className="min-h-0 flex-1 space-y-6 overflow-y-auto p-6">
        {exchanges.length === 0 && !pending && (
          <div className="flex h-full flex-col items-center justify-center text-center">
            <Listener className="mb-3 h-8 w-8" />
            <h3 className="mb-1 font-semibold">Ask Claude about this meeting</h3>
            <p className="max-w-sm text-sm text-gray-600">
              For example, what was decided, who promised what, or a draft of a message to the participants.
            </p>
          </div>
        )}
        {exchanges.map((exchange, index) => (
          <Exchange key={index} question={exchange.question}><Answer text={exchange.answer} /></Exchange>
        ))}
        {pending && (
          <Exchange question={pending.question}>
            {pending.answer && <Answer text={pending.answer} />}
            <p className="flex items-center gap-2 text-sm text-gray-600">
              <Listener isWriting className="h-4 w-4" />
              {pending.answer ? 'Claude is writing...' : 'Claude is reading the meeting...'}
            </p>
          </Exchange>
        )}
      </div>

      <div className="space-y-2 border-t border-gray-200 p-4">
        <Textarea
          aria-label="Question about the meeting"
          placeholder="Ask about this meeting"
          rows={2}
          className="resize-none"
          value={question}
          onChange={(event) => setQuestion(event.target.value)}
          onKeyDown={(event) => {
            // Enter also confirms a word in some input methods
            if (event.key !== 'Enter' || event.shiftKey || event.nativeEvent.isComposing) return;
            event.preventDefault();
            void send();
          }}
        />
        <div className="flex items-center gap-2">
          <ClaudeModelSelect label="Model for the chat" value={chosenModel ?? defaultModel} onChange={setChosenModel} />
          {exchanges.length > 0 && !pending && (
            <Button variant="ghost" size="sm" title="Delete the chat" onClick={() => setIsDeleting(true)}><Trash2 /></Button>
          )}
          {pending ? (
            <Button variant="outline" className="ml-auto" onClick={stop}><Square fill="currentColor" /> Stop</Button>
          ) : (
            <Button className="ml-auto bg-clay-600 hover:bg-clay-700" disabled={!question.trim()} onClick={send}><Send /> Send</Button>
          )}
        </div>
        <p className="text-xs text-gray-600">
          The transcript, the summary and this chat are sent to Anthropic through your Claude account.
        </p>
      </div>

      <ConfirmationModal
        isOpen={isDeleting}
        text="Are you sure you want to delete the chat of this meeting? This action cannot be undone."
        onCancel={() => setIsDeleting(false)}
        onConfirm={() => {
          setIsDeleting(false);
          void clear();
        }}
      />
    </div>
  );
}
