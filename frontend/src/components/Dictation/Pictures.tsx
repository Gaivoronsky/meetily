import React, { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Check, Copy, FolderOpen } from 'lucide-react';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';

const blobOf = (picture: string) => new Blob([Uint8Array.from(atob(picture), (letter) => letter.charCodeAt(0))], { type: 'image/png' });

/** What was drawn on during a dictation. A click shows a picture in its size. */
export function Pictures({ id }: { id: string }) {
  const [pictures, setPictures] = useState<string[]>([]);
  const [open, setOpen] = useState<number | null>(null);
  const [copied, setCopied] = useState<number | null>(null);
  useEffect(() => {
    let isCurrent = true;
    invoke<string[]>('get_dictation_pictures', { id })
      .then((next) => { if (isCurrent) setPictures(next); })
      .catch((error) => console.error('Failed to load the pictures of a dictation:', error));
    return () => { isCurrent = false; };
  }, [id]);

  const copy = async (index: number) => {
    try {
      await navigator.clipboard.write([new ClipboardItem({ 'image/png': blobOf(pictures[index]) })]);
      setCopied(index);
      setTimeout(() => setCopied((shown) => (shown === index ? null : shown)), 1500);
    } catch (reason) {
      toast.error('Could not copy the picture', { description: String(reason) });
    }
  };
  // From there it can be dragged into any program
  const show = async (index: number) => {
    try {
      await invoke('show_dictation_picture', { id, number: index + 1 });
    } catch (reason) {
      toast.error('Could not show the picture', { description: String(reason) });
    }
  };

  if (pictures.length === 0) return null;
  return (
    <ul className="mb-2 flex flex-wrap gap-2">
      {pictures.map((picture, index) => (
        <li key={index} className={open === index ? 'w-full' : undefined}>
          <button
            type="button" aria-expanded={open === index} aria-label={`Image ${index + 1}`} title={`Image ${index + 1}`}
            onClick={() => setOpen(open === index ? null : index)}
            className="block overflow-hidden rounded-lg border border-line-strong focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
          >
            <img src={`data:image/png;base64,${picture}`} alt="" className={open === index ? 'max-w-full' : 'h-20 w-auto object-cover'} />
          </button>
          <div className="mt-1 flex">
            <Button variant="ghost" size="icon" title={`Copy image ${index + 1}`} onClick={() => copy(index)}>
              {copied === index ? <Check className="text-ok-ink" /> : <Copy />}
            </Button>
            <Button variant="ghost" size="icon" title={`Show image ${index + 1} in the Finder`} onClick={() => show(index)}><FolderOpen /></Button>
          </div>
        </li>
      ))}
    </ul>
  );
}
