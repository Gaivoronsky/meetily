import { Fragment, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { ListFilter } from 'lucide-react';
import { Button } from '@/components/ui/button';
import {
  DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuLabel, DropdownMenuRadioGroup, DropdownMenuRadioItem, DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import type { MeetingCard } from '@/hooks/useMeetingCards';
import { cn } from '@/lib/utils';
import { isFiltering, type MeetingFilter, NO_FILTER, speakerNames } from './search';

const PERIODS = [['', 'Any time'], ['7', 'Last 7 days'], ['30', 'Last 30 days'], ['365', 'Last year']];
const LENGTHS = [['', 'Any length'], ['short', 'Up to 15 minutes'], ['middle', '15 minutes to an hour'], ['long', 'Over an hour']];

interface MeetingFilterMenuProps {
  cards: MeetingCard[];
  value: MeetingFilter;
  onChange: (filter: MeetingFilter) => void;
}

/** Which meetings the list shows: from when, how long and with whom. */
export function MeetingFilterMenu({ cards, value, onChange }: MeetingFilterMenuProps) {
  const isOn = isFiltering(value);
  const [names, setNames] = useState<Record<string, string>>({});
  useEffect(() => {
    invoke<Array<{ id: string; name: string }>>('api_list_templates')
      .then((templates) => setNames(Object.fromEntries(templates.map(({ id, name }) => [id, name]))))
      .catch((error) => console.error('Failed to load the templates:', error));
  }, []);
  const speakers = speakerNames(cards);
  // A name that nobody has any more can still be chosen
  if (value.speaker && !speakers.includes(value.speaker)) speakers.push(value.speaker);
  const groups: Array<{ key: keyof MeetingFilter; label: string; options: string[][] }> = [
    { key: 'days', label: 'Date', options: PERIODS },
    { key: 'length', label: 'Length', options: LENGTHS },
  ];
  if (speakers.length > 0) groups.push({ key: 'speaker', label: 'Speaker', options: [['', 'Anyone'], ...speakers.map((name) => [name, name])] });
  const templates = [...new Set(cards.flatMap(({ template }) => template ?? []))];
  if (value.template && !templates.includes(value.template)) templates.push(value.template);
  if (templates.length > 0) {
    // A deleted template has only its ID
    groups.push({ key: 'template', label: 'Summary template', options: [['', 'Any template'], ...templates.map((id) => [id, names[id] ?? id])] });
  }

  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button variant="glass" size="icon" title={isOn ? 'Filter: on' : 'Filter'} aria-label={isOn ? 'Filter: on' : 'Filter'} className={cn(isOn && 'text-brand-ink')}>
          <ListFilter />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="w-56">
        {groups.map(({ key, label, options }) => (
          <Fragment key={key}>
            <DropdownMenuLabel>{label}</DropdownMenuLabel>
            <DropdownMenuRadioGroup value={value[key]} onValueChange={(chosen) => onChange({ ...value, [key]: chosen })}>
              {options.map(([id, name]) => (
                // The menu stays open, so that several things can be chosen
                <DropdownMenuRadioItem key={id} value={id} onSelect={(event) => event.preventDefault()}><span className="truncate">{name}</span></DropdownMenuRadioItem>
              ))}
            </DropdownMenuRadioGroup>
            <DropdownMenuSeparator />
          </Fragment>
        ))}
        <DropdownMenuItem disabled={!isOn} onSelect={() => onChange(NO_FILTER)}>Show all meetings</DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
