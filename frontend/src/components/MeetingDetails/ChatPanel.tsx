import React, { useEffect, useRef, useState } from 'react';
import { ArrowUp, Square, Trash2 } from 'lucide-react';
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
      <div className="selectable ml-auto w-fit max-w-[85%] whitespace-pre-wrap break-words rounded-2xl bg-clay-soft px-3.5 py-2 text-[14px] leading-[21px]">
        {question}
      </div>
      {children}
    </div>
  );
}

function Answer({ text }: { text: string }) {
  return (
    <div className="selectable prose max-w-none break-words text-[14px] leading-[21px] prose-headings:mb-2 prose-headings:mt-5 prose-headings:text-lg prose-headings:font-bold prose-p:my-2 prose-ul:my-2 prose-ol:my-2 prose-li:my-1 prose-th:px-3 prose-th:py-2 prose-th:text-xs prose-th:font-medium prose-th:text-ink-muted prose-td:px-3 prose-td:py-2 prose-td:text-sm">
      {/* Words from the meeting must not make the app load a picture or open a page */}
      <ReactMarkdown
        remarkPlugins={[remarkGfm]}
        disallowedElements={['img', 'a']}
        unwrapDisallowed
        components={{
          table: ({ children }) => (
            <div className="my-3 overflow-x-auto rounded-lg border">
              <table className="!my-0">{children}</table>
            </div>
          ),
        }}
      >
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
    <div className="flex h-full min-h-0 flex-col">
      <div ref={listRef} className="min-h-0 flex-1 overflow-y-auto px-6">
        {exchanges.length === 0 && !pending ? (
          <div className="flex h-full flex-col items-center justify-center text-center">
            <Listener className="mb-3 size-8" />
            <h2 className="mb-1 text-sm font-medium text-ink">Ask Claude about this meeting</h2>
            <p className="max-w-sm text-balance text-sm text-ink-muted">
              For example, what was decided, who promised what, or a draft of a message to the participants.
            </p>
          </div>
        ) : (
          <div className="mx-auto max-w-[720px] space-y-6 pb-6 pt-2">
            {exchanges.map((exchange, index) => (
              <Exchange key={index} question={exchange.question}><Answer text={exchange.answer} /></Exchange>
            ))}
            {pending && (
              <Exchange question={pending.question}>
                {pending.answer && <Answer text={pending.answer} />}
                <p role="status" className="flex items-center gap-2 text-sm text-ink-muted">
                  <Listener isWriting className="size-4" />
                  {pending.answer ? 'Claude is writing...' : 'Claude is reading the meeting...'}
                </p>
              </Exchange>
            )}
          </div>
        )}
      </div>

      <div className="mx-auto w-full max-w-[768px] shrink-0 px-6 pb-3 pt-2">
        <div className="rounded-2xl border border-line-strong bg-[var(--field)] has-[textarea:focus-visible]:ring-2 has-[textarea:focus-visible]:ring-ring">
          <Textarea
            aria-label="Question about the meeting"
            placeholder="Ask about this meeting"
            rows={2}
            className="max-h-48 min-h-0 resize-none border-0 bg-transparent px-3.5 pb-1 pt-2.5 text-[14px] leading-[21px] [field-sizing:content] focus-visible:ring-0"
            value={question}
            onChange={(event) => setQuestion(event.target.value)}
            onKeyDown={(event) => {
              // Enter also confirms a word in some input methods
              if (event.key !== 'Enter' || event.shiftKey || event.nativeEvent.isComposing) return;
              event.preventDefault();
              void send();
            }}
          />
          <div className="flex items-center gap-1 px-2 pb-2">
            {/* Quiet inside the field */}
            <div className="[&>button]:w-auto [&>button]:border-transparent [&>button]:bg-transparent [&>button]:text-ctl [&>button]:text-ink-muted [&>button:hover]:bg-raised">
              <ClaudeModelSelect label="Model for the chat" value={chosenModel ?? defaultModel} onChange={setChosenModel} />
            </div>
            {exchanges.length > 0 && !pending && (
              <Button variant="ghost" size="icon" title="Delete the chat" aria-label="Delete the chat" onClick={() => setIsDeleting(true)}>
                <Trash2 />
              </Button>
            )}
            {pending ? (
              <Button variant="secondary" size="icon" className="ml-auto rounded-full" title="Stop" aria-label="Stop the answer" onClick={stop}>
                <Square fill="currentColor" className="!size-2.5" />
              </Button>
            ) : (
              <Button variant="clay" size="icon" className="ml-auto rounded-full" title="Send" aria-label="Send" disabled={!question.trim()} onClick={send}>
                <ArrowUp />
              </Button>
            )}
          </div>
        </div>
        <p className="mt-2 text-balance text-center text-xs text-ink-muted">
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
