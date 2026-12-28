import React, { useState } from 'react';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover';
import { type MeetingSpeaker, speakerColor, speakerName } from '@/lib/speakers';

interface SpeakerBarProps {
  speakers: MeetingSpeaker[];
  onRename: (key: string, name: string) => Promise<void>;
  onMerge: (fromKey: string, intoKey: string) => Promise<void>;
}

function formatDuration(seconds: number): string {
  const minutes = Math.floor(seconds / 60);
  return `${minutes}:${Math.floor(seconds % 60).toString().padStart(2, '0')}`;
}

/** The speakers of a meeting. Selecting one lets the user name it or merge it with another. */
export function SpeakerBar({ speakers, onRename, onMerge }: SpeakerBarProps) {
  const [openKey, setOpenKey] = useState<string | null>(null);
  if (speakers.length === 0) return null;

  return (
    <div className="flex flex-wrap gap-1 px-3 py-2 max-h-24 overflow-y-auto border-b border-gray-200" aria-label="Speakers">
      {speakers.map((speaker) => (
        <Popover
          key={speaker.key}
          open={openKey === speaker.key}
          onOpenChange={(open) => setOpenKey(open ? speaker.key : null)}
        >
          <PopoverTrigger asChild>
            <button
              type="button"
              className="flex items-center gap-1 px-1.5 py-0.5 text-xs rounded-full border border-gray-200 hover:bg-gray-50"
              title="Rename or merge"
            >
              <span
                className="h-2 w-2 rounded-full"
                style={{ backgroundColor: speakerColor(speaker.key) }}
              />
              <span className="font-medium text-gray-800">{speakerName(speaker.key, speakers)}</span>
              <span className="text-gray-400 tabular-nums">{formatDuration(speaker.seconds)}</span>
            </button>
          </PopoverTrigger>
          <PopoverContent align="start" className="w-64 space-y-3">
            <SpeakerEditor
              speaker={speaker}
              speakers={speakers}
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
  onRename: (name: string) => Promise<void>;
  onMerge: (intoKey: string) => Promise<void>;
}

export function SpeakerEditor({ speaker, speakers, onRename, onMerge }: SpeakerEditorProps) {
  const [name, setName] = useState(speaker.name ?? '');
  const others = speakers.filter(({ key }) => key !== speaker.key);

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
        <Button type="submit" size="sm" variant="blue">Save</Button>
      </form>
      {others.length > 0 && (
        <div className="space-y-1">
          <p className="text-xs text-gray-500">Same person as:</p>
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
