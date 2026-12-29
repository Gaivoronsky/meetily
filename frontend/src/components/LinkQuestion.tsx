import React, { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';

/** In milliseconds, see below */
const TOO_FAST = 1000;

/**
 * The first link that wants to control dictation asks here, see src-tauri/src/links.rs. Web pages can open links too, but
 * they cannot answer for the user.
 */
export function LinkQuestion() {
  const [isOpen, setIsOpen] = useState(false);
  /** Such as "start a dictation". Stays while the dialog fades out */
  const [wish, setWish] = useState('');
  const [canAnswer, setCanAnswer] = useState(false);

  useEffect(() => {
    const ask = async () => {
      try {
        const wanted = await invoke<string | null>('get_link_question');
        if (!wanted) return;
        setWish(wanted);
        setIsOpen(true);
      } catch (error) {
        console.error('Failed to ask for the question of a link:', error);
      }
    };
    // Also one from before this page was there
    const listening = listen('link-question', ask);
    void listening.then(ask);
    return () => { void listening.then((stop) => stop()); };
  }, []);

  // A page can open a link between the two clicks of a double click, or while the user types. So nothing counts as an
  // answer in the first moment, also after Meetily has come to the front again.
  useEffect(() => {
    if (!isOpen) return;
    let timer: ReturnType<typeof setTimeout>;
    const wait = () => {
      clearTimeout(timer);
      setCanAnswer(false);
      timer = setTimeout(() => setCanAnswer(true), TOO_FAST);
    };
    wait();
    window.addEventListener('focus', wait);
    return () => {
      clearTimeout(timer);
      window.removeEventListener('focus', wait);
    };
  }, [isOpen]);

  const answer = async (allowed: boolean) => {
    if (!canAnswer) return;
    setIsOpen(false);
    try {
      await invoke('answer_link_question', { allowed });
    } catch (error) {
      toast.error('Could not save the answer', { description: String(error) });
    }
  };

  return (
    <Dialog open={isOpen} onOpenChange={(open) => { if (!open) void answer(false); }}>
      <DialogContent
        className="max-w-md"
        // Not a button: the next key may be meant for another program
        onOpenAutoFocus={(event) => { event.preventDefault(); (event.currentTarget as HTMLElement).focus(); }}
        onInteractOutside={(event) => event.preventDefault()}
      >
        <DialogHeader>
          <DialogTitle>Let links control dictation?</DialogTitle>
          <DialogDescription>
            A link wants to {wish}. Launchers, scripts and the command line use such links, but any web page can open one too.
          </DialogDescription>
        </DialogHeader>
        <p className="text-sm text-ink-muted">
          The answer counts for all links, and none asks again. You can change it in Settings &gt; Dictation.
        </p>
        <DialogFooter>
          <Button variant="secondary" disabled={!canAnswer} onClick={() => answer(false)}>Don&apos;t allow</Button>
          <Button disabled={!canAnswer} onClick={() => answer(true)}>Allow</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
