"use client";

import { useEffect, useMemo, useRef, useState } from "react";
import { Check, Search } from "lucide-react";
import { LANGUAGE_OPTIONS } from "@/lib/summary-languages";
import { useRecentLanguages } from "@/hooks/useRecentLanguages";

interface LanguagePickerPopoverProps {
  value: string | null;
  onChange: (code: string | null) => void;
  onClose: () => void;
  mode?: "meeting" | "settings";
  autoSubtitle?: string;
}

export function LanguagePickerPopover({
  value,
  onChange,
  onClose,
  mode = "meeting",
  autoSubtitle,
}: LanguagePickerPopoverProps) {
  const { recents } = useRecentLanguages();
  const [query, setQuery] = useState("");
  const containerRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    inputRef.current?.focus();
  }, []);

  useEffect(() => {
    const onDocClick = (e: MouseEvent) => {
      if (!containerRef.current?.contains(e.target as Node)) onClose();
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    document.addEventListener("mousedown", onDocClick);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onDocClick);
      document.removeEventListener("keydown", onKey);
    };
  }, [onClose]);

  const filter = query.trim().toLowerCase();

  const recentCodes = useMemo(() => new Set(recents), [recents]);

  const filteredAll = useMemo(() => {
    const options = mode === "meeting"
      ? LANGUAGE_OPTIONS.filter((l) => !recentCodes.has(l.code))
      : LANGUAGE_OPTIONS;
    if (!filter) return options;
    return options.filter(
      (l) =>
        l.code.toLowerCase().includes(filter) ||
        l.label.toLowerCase().includes(filter),
    );
  }, [filter, mode, recentCodes]);

  const recentsResolved = useMemo(
    () =>
      recents
        .map((code) => LANGUAGE_OPTIONS.find((l) => l.code === code))
        .filter((l): l is (typeof LANGUAGE_OPTIONS)[number] => Boolean(l))
        .filter(
          (l) =>
            !filter ||
            l.code.toLowerCase().includes(filter) ||
            l.label.toLowerCase().includes(filter),
        ),
    [recents, filter],
  );

  const showAuto = mode === "meeting" && (!filter || "auto".includes(filter));
  const showRecents = mode === "meeting" && recentsResolved.length > 0;
  const hasNoResults =
    filteredAll.length === 0 && recentsResolved.length === 0 && !showAuto;

  const option = (key: string, code: string | null, label: string, hint?: string) => {
    const isSelected = value === code;
    return (
      <button
        key={key}
        type="button"
        aria-pressed={isSelected}
        onClick={() => onChange(code)}
        className="flex w-full items-center gap-2 rounded-sm px-2 py-1 text-left text-sm text-ink hover:bg-raised focus-visible:bg-raised focus-visible:outline-none"
      >
        <span className="min-w-0 flex-1">
          {label}
          {hint && <span className="block text-xs text-ink-muted">{hint}</span>}
        </span>
        {code && <span className="text-xs text-ink-muted">{code}</span>}
        {isSelected && <Check aria-hidden="true" className="size-3.5 shrink-0 text-brand-ink" />}
      </button>
    );
  };
  const heading = (text: string) => <div className="px-2 pb-1 pt-1.5 text-xs text-ink-muted">{text}</div>;

  return (
    <div
      ref={containerRef}
      className="w-64 overflow-hidden rounded-lg border border-line-strong bg-popover text-ink shadow-float"
      role="dialog"
      aria-label="Pick summary language"
    >
      <div className="flex items-center gap-2 border-b px-3">
        <Search aria-hidden="true" className="size-3.5 shrink-0 text-ink-muted" />
        <input
          ref={inputRef}
          type="text"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder="Find a language"
          aria-label="Find a language"
          className="h-8 min-w-0 flex-1 bg-transparent text-sm outline-none placeholder:text-ink-muted"
        />
      </div>

      <div className="max-h-[min(20rem,calc(var(--radix-popover-content-available-height)-42px))] overflow-y-auto p-1">
        {showRecents && (
          <>
            {heading("Recently used")}
            {recentsResolved.map((opt) => option(`recent-${opt.code}`, opt.code, opt.label))}
            <div className="mx-2 my-1 h-px bg-line" />
          </>
        )}

        {showAuto && option("auto", null, "Auto", autoSubtitle)}

        {filteredAll.length > 0 && heading(mode === "meeting" ? "Other languages" : "All languages")}
        {filteredAll.map((opt) => option(`all-${opt.code}`, opt.code, opt.label))}

        {hasNoResults && <div className="px-2 py-1.5 text-sm text-ink-muted">No language found</div>}
      </div>
    </div>
  );
}
