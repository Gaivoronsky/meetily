'use client';

import { useState } from 'react';
import { Pin, Plus, X } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Popover, PopoverTrigger, PopoverContent } from '@/components/ui/popover';
import { SettingsBlock } from '@/components/ui/settings-group';
import { LanguagePickerPopover } from '@/components/LanguagePickerPopover';
import { useRecentLanguages } from '@/hooks/useRecentLanguages';
import { labelForCode } from '@/lib/summary-languages';

/** The limit of useRecentLanguages */
const MAX_RECENTS = 5;

export function SummaryLanguageSettings() {
  const { recents, pinned, addRecent, removeRecent, setPinned } = useRecentLanguages();
  const [pickerOpen, setPickerOpen] = useState(false);

  // A meeting can push the pinned language out of the recent ones. It must still be possible to unpin it.
  const languages = pinned && !recents.includes(pinned) ? [pinned, ...recents] : recents;

  const togglePin = (code: string) => {
    setPinned(pinned === code ? null : code);
  };

  return (
    <SettingsBlock className="space-y-2">
      <div>
        <div>Summary languages</div>
        <div className="text-xs text-ink-muted">
          {pinned
            ? `New summaries are in ${labelForCode(pinned)}. The others are one click away in a meeting.`
            : 'Summaries are in the main language of the meeting, unless you pin another one.'}
        </div>
      </div>

      <div className="flex flex-wrap items-center gap-1.5">
        {languages.map((code) => {
          const isPinned = pinned === code;
          return (
            <span
              key={code}
              className={`inline-flex h-7 items-center rounded-md border text-ctl ${
                isPinned ? 'border-brand-bright bg-brand-soft' : 'border-line bg-control'
              }`}
            >
              <button
                type="button"
                aria-label={isPinned ? `Unpin ${labelForCode(code)} as default` : `Pin ${labelForCode(code)} as default`}
                aria-pressed={isPinned}
                title={isPinned ? 'Click to unset as default' : 'Click to set as default'}
                onClick={() => togglePin(code)}
                className={`flex h-full items-center gap-1.5 rounded-md pl-2.5 pr-1.5 hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring ${
                  isPinned ? 'text-ink' : 'text-ink-muted'
                }`}
              >
                <Pin className={`size-3 ${isPinned ? 'text-brand-ink' : ''}`} fill={isPinned ? 'currentColor' : 'none'} />
                {labelForCode(code)}
              </button>
              <button
                type="button"
                aria-label={`Remove ${labelForCode(code)}`}
                title="Remove"
                onClick={() => removeRecent(code)}
                className="flex h-full items-center rounded-md px-1.5 text-ink-muted hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
              >
                <X className="size-3" />
              </button>
            </span>
          );
        })}

        {/* Without `modal` the list does not scroll inside the settings dialog */}
        <Popover open={pickerOpen} onOpenChange={setPickerOpen} modal>
          <PopoverTrigger asChild>
            <Button
              type="button"
              variant="outline"
              disabled={recents.length >= MAX_RECENTS}
              className="px-2.5"
            >
              <Plus /> Add language
            </Button>
          </PopoverTrigger>
          <PopoverContent align="start" className="w-auto p-0 border-0 shadow-none bg-transparent">
            <LanguagePickerPopover
              mode="settings"
              value={null}
              onChange={(code) => {
                if (code) addRecent(code);
                setPickerOpen(false);
              }}
              onClose={() => setPickerOpen(false)}
            />
          </PopoverContent>
        </Popover>
        {recents.length >= MAX_RECENTS && (
          <span className="text-xs text-ink-muted">{`At most ${MAX_RECENTS}. Remove one to add another.`}</span>
        )}
      </div>
    </SettingsBlock>
  );
}
