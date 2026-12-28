import React from 'react';
import { cn } from '@/lib/utils';

// 16 x 16 pixels. H: headphones, B: body, F: feet, E: eyes, O: outline of the notebook, W: paper,
// 1 and 2: lines of text, P: pencil
const IDLE = [
  '....HHHHHHHH....',
  '...H........H...',
  '..H.BBBBBBBB.H..',
  '..HBBBBBBBBBBH..',
  '.HHBBBBBBBBBBHH.',
  'HHHBBEBBBBEBBHHH',
  'HHHBBEBBBBEBBHHH',
  'HHHBBBBBBBBBBHHH',
  '.HHBBBBBBBBBBHH.',
  '...BBBBBBBBBB...',
  '...BBBBBBBBBB...',
  '...BBBBBBBBBB...',
  '....BBBBBBBB....',
  '....FF....FF....',
  '....FF....FF....',
  '................',
];
const WRITING = [
  '....HHHHHHHH....',
  '...H........H...',
  '..H.BBBBBBBB.H..',
  '..HBBBBBBBBBBH..',
  '.HHBBBBBBBBBBHH.',
  'HHHBBBBBBBBBBHHH',
  'HHHBBEBBBBEBBHHH',
  'HHHBBEBBBBEBBHHH',
  '.HHBBBBBBBBBBHH.',
  '...BBBBBBBBBB...',
  '...BBBOOOOOOOO..',
  '...BBBOWWWWWWO..',
  '....BBOW1111WO..',
  '....FFOWWWWWWO..',
  '....FFOW222WWO..',
  '......OOOOOOOO..',
];
const PENCIL = [...Array(9).fill(''), '..............P', '.............P', '............P', '...........O'];

/** Path of all pixels with one letter. */
const pixels = (sprite: string[], letter: string) => sprite
  .flatMap((row, y) => Array.from(row.matchAll(new RegExp(`${letter}+`, 'g')),
    (run) => `M${run.index} ${y}h${run[0].length}v1h-${run[0].length}z`))
  .join('');

interface ListenerProps {
  /** Writes in a notebook while Claude is working */
  isWriting?: boolean;
  className?: string;
}

/**
 * Meetily's own character for the places where Claude works. Not the logo or the mascot of Claude:
 * those belong to Anthropic. The animations are in globals.css.
 */
export function Listener({ isWriting = false, className }: ListenerProps) {
  const sprite = isWriting ? WRITING : IDLE;
  return (
    <svg viewBox="0 0 16 16" shapeRendering="crispEdges" aria-hidden="true" className={cn('listener shrink-0', className)}>
      <path className="fill-clay-body" d={pixels(sprite, 'B')} />
      <path className="fill-clay-600" d={pixels(sprite, 'F')} />
      <path className="fill-brand-bright" d={pixels(sprite, 'H')} />
      <path fill="#3A2A25" className="listener-eyes" d={pixels(sprite, 'E')} />
      {isWriting && (
        <>
          <path fill="#3A2A25" d={pixels(sprite, 'O')} />
          <path fill="white" d={pixels(sprite, '[W12]')} />
          <path className="listener-line fill-clay-body" d={pixels(sprite, '1')} />
          <path className="listener-line listener-line-2 fill-clay-body" d={pixels(sprite, '2')} />
          <g className="listener-pencil">
            <path fill="#F2C14E" d={pixels(PENCIL, 'P')} />
            <path fill="#3A2A25" d={pixels(PENCIL, 'O')} />
          </g>
        </>
      )}
    </svg>
  );
}
