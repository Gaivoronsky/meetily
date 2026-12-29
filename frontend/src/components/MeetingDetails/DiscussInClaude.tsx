import React, { useState } from 'react';
import { MessageCircle } from 'lucide-react';
import { ProgramIcon } from '@/components/Dictation/ProgramIcon';
import { Button } from '@/components/ui/button';
import { usePlatform } from '@/hooks/usePlatform';

/** The icon of the Claude app of this Mac, or a plain one without it */
export const ClaudeIcon = ({ className }: { className?: string }) => (
  <ProgramIcon id="com.anthropic.claudefordesktop" className={className} fallback={<MessageCircle aria-hidden="true" />} />
);

/** In the header of a meeting. Only macOS can open the app with a text. */
export function DiscussInClaude({ disabled, onDiscuss }: { disabled: boolean; onDiscuss: () => Promise<void> }) {
  // Claude would get the text once more with a second click
  const [isOpening, setIsOpening] = useState(false);
  if (usePlatform() !== 'macos') return null;
  const discuss = async () => {
    setIsOpening(true);
    await onDiscuss();
    setIsOpening(false);
  };
  return (
    <Button variant="glass" size="icon" title="Discuss in Claude" aria-label="Discuss in Claude" disabled={disabled || isOpening} onClick={() => void discuss()}>
      <ClaudeIcon className="size-[18px]" />
    </Button>
  );
}
