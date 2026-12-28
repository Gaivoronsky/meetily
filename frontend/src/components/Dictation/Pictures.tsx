import React, { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';

/** What was drawn on during a dictation. A click shows a picture in its size. */
export function Pictures({ id }: { id: string }) {
  const [pictures, setPictures] = useState<string[]>([]);
  const [open, setOpen] = useState<number | null>(null);
  useEffect(() => {
    let isCurrent = true;
    invoke<string[]>('get_dictation_pictures', { id })
      .then((next) => { if (isCurrent) setPictures(next); })
      .catch((error) => console.error('Failed to load the pictures of a dictation:', error));
    return () => { isCurrent = false; };
  }, [id]);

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
        </li>
      ))}
    </ul>
  );
}
