import React, { useState } from 'react';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover';
import { type MeetingSpeaker, speakerColor, speakerName } from '@/lib/speakers';
import { formatDuration } from '@/lib/time';
import { cn } from '@/lib/utils';

interface SpeakerBarProps {
  speakers: MeetingSpeaker[];
  /** Who was invited, as the calendar says. Dictations have nobody */
  attendees?: string[];
  onRename: (key: string, name: string) => Promise<void>;
  onMerge: (fromKey: string, intoKey: string) => Promise<void>;
  className?: string;
}

/** The speakers of a meeting or a dictation. Selecting one lets the user name it or merge it with another. */
export function SpeakerBar({ speakers, attendees = [], onRename, onMerge, className }: SpeakerBarProps) {
  const [openKey, setOpenKey] = useState<string | null>(null);
  if (speakers.length === 0) return null;

  return (
    <div role="group" aria-label="Speakers" className={cn('flex max-h-28 shrink-0 flex-wrap gap-1.5 overflow-y-auto px-[var(--transcript-side,20px)] pb-1 pt-0.5', className)}>
      {speakers.map((speaker) => (
        <Popover
          key={speaker.key}
          open={openKey === speaker.key}
          onOpenChange={(open) => setOpenKey(open ? speaker.key : null)}
        >
          <PopoverTrigger asChild>
            <button
              type="button"
              className="flex max-w-full items-center gap-1.5 rounded-lg px-2 py-1 text-xs hover:brightness-125 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
              style={{ backgroundColor: `color-mix(in srgb, ${speakerColor(speaker.key)} 14%, transparent)` }}
              title={`${speakerName(speaker.key, speakers)}: rename or merge`}
            >
              <span className="truncate font-semibold" style={{ color: speakerColor(speaker.key) }}>
                {speakerName(speaker.key, speakers)}
              </span>
              {speaker.seconds > 0 && <span className="tabular-nums text-ink-muted">{formatDuration(speaker.seconds)}</span>}
            </button>
          </PopoverTrigger>
          <PopoverContent align="start" className="w-64 space-y-3">
            <SpeakerEditor
              speaker={speaker}
              speakers={speakers}
              attendees={attendees}
              onRename={async (name) => {
                await onRename(speaker.key, name);
                setOpenKey(null);
              }}
              onMerge={async (intoKey) => {
                await onMerge(speaker.key, intoKey);
                setOpenKey(null);
              }}
            />
          </PopoverContent>
        </Popover>
      ))}
    </div>
  );
}

interface SpeakerEditorProps {
  speaker: MeetingSpeaker;
  speakers: MeetingSpeaker[];
  attendees: string[];
  onRename: (name: string) => Promise<void>;
  onMerge: (intoKey: string) => Promise<void>;
}

export function SpeakerEditor({ speaker, speakers, attendees, onRename, onMerge }: SpeakerEditorProps) {
  const [name, setName] = useState(speaker.name ?? '');
  const others = speakers.filter(({ key }) => key !== speaker.key);
  // Who has a name already is not somebody else. What is typed makes a long list short
  const typed = name === speaker.name ? '' : name.trim().toLowerCase();
  const suggestions = attendees.filter((attendee) => (
    !speakers.some((known) => known.name === attendee) && attendee.toLowerCase().includes(typed)
  ));

  return (
    <>
      <form
        className="flex gap-2"
        onSubmit={(event) => {
          event.preventDefault();
          void onRename(name);
        }}
      >
        <Input
          autoFocus
          value={name}
          onChange={(event) => setName(event.target.value)}
          placeholder={speakerName(speaker.key, [])}
          aria-label="Speaker name"
          maxLength={80}
        />
        <Button type="submit">Save</Button>
      </form>
      {suggestions.length > 0 && (
        <div className="space-y-1">
          <p className="text-xs text-ink-muted">Invited in the calendar:</p>
          <div className="flex max-h-28 flex-wrap gap-1 overflow-y-auto">
            {suggestions.map((attendee) => (
              <Button key={attendee} type="button" size="sm" variant="outline" className="max-w-full" title={attendee} onClick={() => void onRename(attendee)}>
                <span className="truncate">{attendee}</span>
              </Button>
            ))}
          </div>
        </div>
      )}
      {others.length > 0 && (
        <div className="space-y-1">
          <p className="text-xs text-ink-muted">Same person as:</p>
          <div className="flex flex-wrap gap-1">
            {others.map(({ key }) => (
              <Button key={key} type="button" size="sm" variant="outline" onClick={() => void onMerge(key)}>
                {speakerName(key, speakers)}
              </Button>
            ))}
          </div>
        </div>
      )}
    </>
  );
}
