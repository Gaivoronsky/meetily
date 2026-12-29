import React, { useState } from 'react';
import { Check, ChevronsUpDown, Loader2 } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Command, CommandEmpty, CommandGroup, CommandInput, CommandItem, CommandList } from '@/components/ui/command';
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover';
import { cn } from '@/lib/utils';

interface SearchSelectProps {
  /** What is chosen, for screen readers */
  label: string;
  value: string;
  options: Array<{ value: string; label: string; hint?: string }>;
  onChange: (value: string) => void;
  /** Loads options that are not needed before */
  onOpen?: () => void;
  placeholder: string;
  searchPlaceholder: string;
  empty: string;
  isLoading?: boolean;
  disabled?: boolean;
  className?: string;
}

/** Every word must occur. A code like "de" comes before the names that contain it. */
export function matchOption(value: string, search: string, keywords: string[] = []) {
  const query = search.trim().toLowerCase();
  if (value.toLowerCase() === query) return 1;
  const text = [value, ...keywords].join(' ').toLowerCase();
  return query.split(/\s+/).every((word) => text.includes(word)) ? 0.5 : 0;
}

/** A select for long lists: with a search field. */
export function SearchSelect({
  label,
  value,
  options,
  onChange,
  onOpen,
  placeholder,
  searchPlaceholder,
  empty,
  isLoading = false,
  disabled = false,
  className,
}: SearchSelectProps) {
  const [isOpen, setIsOpen] = useState(false);
  const shown = options.find((option) => option.value === value)?.label ?? value;

  return (
    // Without `modal` the list does not scroll inside a dialog
    <Popover open={isOpen} onOpenChange={(open) => { setIsOpen(open); if (open) onOpen?.(); }} modal>
      <PopoverTrigger asChild>
        <Button
          type="button"
          variant="outline"
          role="combobox"
          aria-expanded={isOpen}
          aria-label={`${label}: ${shown || placeholder}`}
          title={shown}
          disabled={disabled}
          className={cn('justify-between border-line pl-2.5 pr-1.5', className)}
        >
          <span className={cn('truncate', !shown && 'text-ink-muted')}>{shown || placeholder}</span>
          <ChevronsUpDown className="!size-3 text-ink-muted" />
        </Button>
      </PopoverTrigger>
      <PopoverContent className="w-[260px] p-0" align="end">
        <Command defaultValue={value} filter={matchOption}>
          <CommandInput placeholder={searchPlaceholder} />
          <CommandList>
            {isLoading ? (
              <p className="flex items-center justify-center gap-2 py-6 text-sm text-ink-muted">
                <Loader2 className="size-3.5 animate-spin" /> Loading models...
              </p>
            ) : (
              <>
                <CommandEmpty>{empty}</CommandEmpty>
                <CommandGroup>
                  {options.map((option) => (
                    <CommandItem
                      key={option.value}
                      value={option.value}
                      keywords={[option.label]}
                      onSelect={() => {
                        onChange(option.value);
                        setIsOpen(false);
                      }}
                    >
                      <span className="min-w-0 flex-1 truncate" title={option.label}>{option.label}</span>
                      {option.hint && <span className="text-xs text-ink-muted">{option.hint}</span>}
                      {option.value === value && <Check />}
                    </CommandItem>
                  ))}
                </CommandGroup>
              </>
            )}
          </CommandList>
        </Command>
      </PopoverContent>
    </Popover>
  );
}
