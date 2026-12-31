import React from 'react';
import { isMotionReduced } from '@/lib/utils';

/** More would take too long, one after the other */
const MOST = 12;
const SINK_MS = 950;
const APART_MS = 75;

interface Words {
  copies: Array<{ copy: HTMLElement; /** From here to the lower edge of the page */ depth: number }>;
  /** Above this the text is cut off, because it scrolls */
  top: number;
}

/** The lines of the live text that can be seen now, each at its place */
function copyWords(page: HTMLElement | null): Words | null {
  const text = page?.querySelector('[data-live-text]');
  if (!page || !text) return null;
  const [around, seen] = [page.getBoundingClientRect(), text.getBoundingClientRect()];
  const copies = Array.from(text.querySelectorAll<HTMLElement>('[id^="segment-"]'), (line) => ({ line, box: line.getBoundingClientRect() }))
    .filter(({ box }) => box.bottom > seen.top && box.top < seen.bottom)
    .slice(-MOST)
    .map(({ line, box }) => {
      const copy = line.cloneNode(true) as HTMLElement;
      copy.removeAttribute('id');
      Object.assign(copy.style, {
        position: 'absolute', left: `${box.left - around.left}px`, top: `${box.top - around.top}px`, width: `${box.width}px`,
      });
      return { copy, depth: around.bottom - box.top };
    });
  return { copies, top: seen.top - around.top };
}

/** The newest line goes first */
function sink({ copies, top }: Words, layer: HTMLElement) {
  layer.style.clipPath = `inset(${top}px 0 0)`;
  [...copies].reverse().forEach(({ copy, depth }, index) => {
    layer.append(copy);
    copy.animate([
      { transform: 'none', filter: 'blur(0)', opacity: 1 },
      { opacity: 0.8, offset: 0.35 },
      { transform: `translateY(${Math.round(depth * 0.8)}px) scale(.96,.7)`, filter: 'blur(14px)', opacity: 0 },
    ], { duration: SINK_MS, delay: index * APART_MS, easing: 'cubic-bezier(.5,0,.85,.4)', fill: 'forwards' }).onfinish = () => copy.remove();
  });
}

interface SinkingWordsProps {
  page: React.RefObject<HTMLElement>;
  isVeiled: boolean;
}

/**
 * When the veil comes, the words of the recording sink into the light. They are copies: the page itself is hidden, and goes
 * on with its work. This is a class because only a class can look at the page before React changes it. The line below the
 * words goes at the stop, and all of them would jump.
 */
export class SinkingWords extends React.Component<SinkingWordsProps> {
  private layer = React.createRef<HTMLDivElement>();

  getSnapshotBeforeUpdate(last: SinkingWordsProps): Words | null {
    const begins = this.props.isVeiled && !last.isVeiled;
    return begins && !isMotionReduced() ? copyWords(this.props.page.current) : null;
  }

  componentDidUpdate(last: SinkingWordsProps, _state: unknown, words: Words | null) {
    const layer = this.layer.current;
    if (!layer) return;
    if (words) sink(words, layer);
    // The user wants to see the text at once
    else if (last.isVeiled && !this.props.isVeiled) layer.replaceChildren();
  }

  render() {
    return <div ref={this.layer} aria-hidden="true" className="pointer-events-none absolute inset-0 z-[2] overflow-hidden" />;
  }
}
