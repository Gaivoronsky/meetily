import React, { useState } from 'react';
import { ArrowDownToLine, CircleCheck, X } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { useUpdates, type Release } from '@/hooks/useUpdates';
import { ReleaseNotes } from './ReleaseNotes';
import { IN_PLACE, useUpdateDialog } from './UpdateDialog';

interface NewsProps {
  title: string;
  text?: string;
  release: Release;
  icon: React.ReactNode;
  /** Name of the button that puts it away */
  closes: string;
  onClose: () => void;
  children?: React.ReactNode;
}

/** A version, with what is new in it under the row */
function News({ title, text, release, icon, closes, onClose, children }: NewsProps) {
  const [isShown, setIsShown] = useState(false);
  return (
    <section aria-label="Updates" className="rounded-card border border-line bg-card px-4 py-3">
      <div className="flex items-center gap-2">
        {icon}
        <div className="ml-2 min-w-0 flex-1">
          <p>{title}</p>
          {text && <p className="text-ctl text-ink-muted">{text}</p>}
        </div>
        <Button variant="ghost" aria-expanded={isShown} onClick={() => setIsShown(!isShown)}>What is new</Button>
        {children}
        <Button variant="ghost" size="icon" onClick={onClose} aria-label={closes} title={closes}><X /></Button>
      </div>
      {isShown && <ReleaseNotes className="mt-3 border-t pt-2">{release.notes}</ReleaseNotes>}
    </section>
  );
}

function Question({ onAnswer }: { onAnswer: (enabled: boolean) => void }) {
  return (
    <section aria-label="Updates" className="flex items-center gap-4 rounded-card border border-line bg-card px-4 py-3">
      <ArrowDownToLine aria-hidden="true" className="size-4 shrink-0 text-ink-muted" />
      <div className="min-w-0 flex-1">
        <p>May Tandem look once a day whether there is a new version?</p>
        <p className="text-ctl text-ink-muted">It asks GitHub for a small file. GitHub sees your IP address, and nothing about you or your meetings.</p>
      </div>
      <div className="flex shrink-0 gap-2">
        <Button variant="secondary" onClick={() => onAnswer(true)}>Look once a day</Button>
        <Button variant="secondary" onClick={() => onAnswer(false)}>No</Button>
      </div>
    </section>
  );
}

/** On Home, one at a time: that a new version is in its place, that there is one, or whether Tandem may look for it */
export function UpdateCard() {
  const { updates, change } = useUpdates();
  const { open, dialog } = useUpdateDialog(updates);
  if (!updates) return null;
  const { version, looks, found, is_in_place, is_put_away, installed } = updates;

  let card = null;
  if (installed) {
    card = (
      <News
        title={`Tandem ${version} is here`} text="macOS takes it for another app, so it needs your permissions again." release={installed}
        icon={<CircleCheck aria-hidden="true" className="size-4 shrink-0 text-ok-ink" />}
        closes="Close" onClose={() => void change('update_news_read')}
      />
    );
  } else if (found && !is_put_away) {
    card = (
      <News
        // Another version begins with its notes closed
        key={found.version} title={`Tandem ${found.version} is out`} text={is_in_place ? IN_PLACE : undefined} release={found}
        icon={<ArrowDownToLine aria-hidden="true" className="size-4 shrink-0 text-ink-muted" />}
        closes="Do not show this version any more" onClose={() => void change('put_update_away', { version: found.version })}
      >
        <Button variant="secondary" onClick={open}>Update...</Button>
      </News>
    );
  } else if (looks === null) {
    card = <Question onAnswer={(enabled) => void change('set_daily_look', { enabled })} />;
  }
  return <>{card}{dialog}</>;
}
