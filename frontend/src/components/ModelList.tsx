import React, { useContext, useEffect, useRef, useState } from 'react';
import { AlertCircle, AlertTriangle, Check, Loader2, Star, Trash2, type LucideIcon } from 'lucide-react';
import { ConfirmationModal } from '@/components/ConfirmationModel/confirmation-modal';
import { Button } from '@/components/ui/button';
import { SettingsBlock, SettingsGroup } from '@/components/ui/settings-group';
import { DictationContext } from '@/contexts/DictationContext';
import { RATING_STEPS, formatModelSize, modelRatings } from '@/lib/model-list';
import { cn } from '@/lib/utils';
import type { ModelStatus } from '@/lib/whisper';

// The columns at the right have the same width in every row, so that they line up
const RATINGS = 'w-[76px] shrink-0';
const SIZE = 'w-[66px] shrink-0 whitespace-nowrap text-right';
const ACTIONS = 'flex w-[108px] shrink-0 items-center justify-end gap-1';

interface ModelListProps {
  title: string;
  description?: React.ReactNode;
  /** Right of the title */
  action?: React.ReactNode;
  /** Title of the column with speed and accuracy, if these models have them */
  ratings?: string;
  isLoading?: boolean;
  error?: string | null;
  onRetry?: () => void;
  /** Shown when there are no rows */
  empty?: React.ReactNode;
  /** A search for models of all lists. Without a match this list is not there */
  query?: string;
  children?: React.ReactNode;
}

/** The models of one engine or provider. Its children are ModelRow. */
export function ModelList({ title, description, action, ratings, isLoading, error, onRetry, empty, query, children }: ModelListProps) {
  const hasRows = !isLoading && !error && React.Children.toArray(children).length > 0;
  if (query && !isLoading && !error && !hasRows) return null;
  return (
    <SettingsGroup title={title} description={description} action={action}>
      {isLoading && (
        <SettingsBlock className="flex items-center gap-2 text-ink-muted">
          <Loader2 className="size-3.5 animate-spin" /> Loading models...
        </SettingsBlock>
      )}
      {!isLoading && error && (
        <SettingsBlock className="flex items-center gap-4">
          <div className="min-w-0 flex-1">
            <p>Could not load the models</p>
            <Note icon={AlertCircle} className="text-danger-ink">{error}</Note>
          </div>
          <Button size="sm" variant="secondary" onClick={onRetry}>Try again</Button>
        </SettingsBlock>
      )}
      {!isLoading && !error && !hasRows && <SettingsBlock className="text-ink-muted">{empty}</SettingsBlock>}
      {hasRows && ratings && (
        <div aria-hidden="true" className="flex gap-3 py-2 text-xs text-ink-muted">
          <span className="flex-1">Model</span>
          <span className={cn(RATINGS, 'whitespace-nowrap')}>{ratings}</span>
          <span className={SIZE}>Size</span>
          <span className={ACTIONS} />
        </div>
      )}
      {hasRows && children}
    </SettingsGroup>
  );
}

function Note({ icon: Icon, className, children }: { icon: LucideIcon; className: string; children: React.ReactNode }) {
  return (
    <p className={cn('flex gap-1 text-xs', className)}>
      <Icon aria-hidden="true" className="mt-px size-3 shrink-0" />
      <span className="selectable min-w-0 [overflow-wrap:anywhere]">{children}</span>
    </p>
  );
}

function Ratings({ speed, accuracy }: { speed?: string; accuracy?: string }) {
  const ratings = modelRatings(speed, accuracy);
  if (ratings.length === 0) return null;
  const text = ratings.map(({ name, word }) => `${name}: ${word.toLowerCase()}`).join(', ');
  return (
    <span role="img" aria-label={text} title={text} className={cn(RATINGS, 'space-y-1')}>
      {ratings.map(({ name, value }) => (
        <span key={name} className="flex gap-0.5">
          {Array.from({ length: RATING_STEPS }, (_, index) => (
            <span key={index} className={cn('h-0.5 flex-1 rounded-full', index < value ? 'bg-ink-muted' : 'bg-line-strong')} />
          ))}
        </span>
      ))}
    </span>
  );
}

/** Puts a model first where a mode chooses one. Only where there are modes. */
export function ModelStar({ id, name }: { id: string; name: string }) {
  const dictation = useContext(DictationContext);
  if (!dictation?.overview?.supported) return null;
  const starred = dictation.overview.settings.starred_models ?? [];
  const isStarred = starred.includes(id);
  return (
    <Button
      size="icon" variant="ghost" className="size-6" aria-pressed={isStarred} aria-label={`Star ${name}`} title="First in the lists of the modes"
      onClick={() => dictation.changeSettings({ starred_models: isStarred ? starred.filter((other) => other !== id) : [...starred, id] })}
    >
      <Star className={isStarred ? 'fill-warn text-warn' : undefined} />
    </Button>
  );
}

interface ModelRowProps {
  name: string;
  /** As a mode names it, for its star */
  id?: string;
  /** What the model is good for, in a few words */
  about?: string;
  isRecommended?: boolean;
  /** Words of the backend, like "Very Fast" and "High" */
  speed?: string;
  accuracy?: string;
  /** In MB, or a ready text */
  size: number | string;
  status: ModelStatus;
  /** After the percent, instead of the downloaded size */
  progressDetails?: string;
  isCancelling?: boolean;
  isSelected: boolean;
  /** The choice is applied only when the form is saved */
  isDraft?: boolean;
  onSelect?: () => void;
  onDownload?: () => void;
  onCancel?: () => void;
  /** Without it the model cannot be deleted */
  onDelete?: () => void;
}

/** One model with everything that can be done with it. */
export function ModelRow({
  name,
  id,
  about,
  isRecommended,
  speed,
  accuracy,
  size,
  status,
  progressDetails,
  isCancelling = false,
  isSelected,
  isDraft = false,
  onSelect,
  onDownload,
  onCancel,
  onDelete,
}: ModelRowProps) {
  const [isConfirming, setIsConfirming] = useState(false);
  const chosenRef = useRef<HTMLSpanElement>(null);
  const wasChosenHere = useRef(false);

  // The button that was pressed is gone
  useEffect(() => {
    if (isSelected && wasChosenHere.current) chosenRef.current?.focus();
    wasChosenHere.current = false;
  }, [isSelected]);

  const isAvailable = status === 'Available';
  const isCorrupted = typeof status === 'object' && 'Corrupted' in status;
  const error = typeof status === 'object' && 'Error' in status ? status.Error : null;
  const progress = typeof status === 'object' && 'Downloading' in status ? Math.round(status.Downloading.progress) : null;
  const isDownloading = progress !== null || isCancelling;
  const sizeText = typeof size === 'number' ? formatModelSize(size) : size;
  const downloaded = progressDetails
    ?? (typeof size === 'number' ? `${formatModelSize(size * (progress ?? 0) / 100)} of ${sizeText}` : null);

  const action = (label: string, onClick?: () => void) => (
    <Button size="sm" variant="secondary" className="min-w-[80px]" aria-label={`${label} ${name}`} onClick={onClick}>
      {label}
    </Button>
  );

  return (
    <div className="py-2.5">
      <div className="flex min-h-[26px] items-center gap-3">
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-x-2 gap-y-0.5">
            <span className="min-w-0 text-sm [overflow-wrap:anywhere]">{name}</span>
            {isRecommended && <span className="rounded bg-raised px-1.5 text-2xs font-medium">Recommended</span>}
            {id && isAvailable && <ModelStar id={id} name={name} />}
          </div>
          {isDownloading ? (
            <p className="text-xs tabular-nums text-ink-muted">
              {isCancelling ? 'Cancelling…' : [`${progress}%`, downloaded].filter(Boolean).join(' · ')}
            </p>
          ) : (
            about && <p className="text-xs text-ink-muted">{about}</p>
          )}
        </div>

        <Ratings speed={speed} accuracy={accuracy} />
        <span className={`${SIZE} text-ctl tabular-nums text-ink-muted`}>{sizeText}</span>

        <div className={ACTIONS}>
          {!isDownloading && (isAvailable || isCorrupted) && onDelete && (
            <Button
              size="icon"
              variant="ghost"
              className="size-6 hover:text-danger-ink"
              title="Delete model to free up space"
              aria-label={`Delete ${name}`}
              onClick={() => (isAvailable ? setIsConfirming(true) : onDelete())}
            >
              <Trash2 />
            </Button>
          )}
          {isDownloading ? (
            onCancel && (
              <Button
                size="sm"
                variant="secondary"
                className="min-w-[80px]"
                title="Cancel download"
                aria-label={`Cancel download of ${name}`}
                disabled={isCancelling}
                onClick={onCancel}
              >
                Cancel
              </Button>
            )
          ) : isAvailable && isSelected ? (
            <span ref={chosenRef} tabIndex={-1} className="flex min-w-[80px] items-center justify-center gap-1 text-ctl text-brand-ink outline-none">
              <Check aria-hidden="true" className="size-3.5" /> {isDraft ? 'Selected' : 'In use'}
            </span>
          ) : isAvailable ? action(isDraft ? 'Select' : 'Use', onSelect && (() => {
            wasChosenHere.current = true;
            onSelect();
          }))
            : error !== null ? action('Retry', onDownload)
              : isCorrupted ? action('Repair', onDownload)
                : action('Download', onDownload)}
        </div>
      </div>

      {error !== null && !isDownloading && (
        <Note icon={AlertCircle} className="mt-1 text-danger-ink">{error || 'The download failed'}</Note>
      )}
      {isCorrupted && !isDownloading && (
        <Note icon={AlertTriangle} className="mt-1 text-warn-ink">The file is damaged. Repair downloads it again.</Note>
      )}
      {progress !== null && (
        <div
          role="progressbar"
          aria-label={`Downloading ${name}`}
          aria-valuenow={progress}
          aria-valuemin={0}
          aria-valuemax={100}
          className="mt-2 h-1 overflow-hidden rounded-full bg-raised"
        >
          <div className="h-full rounded-full bg-brand-bright transition-[width]" style={{ width: `${progress}%` }} />
        </div>
      )}

      {onDelete && (
        <ConfirmationModal
          isOpen={isConfirming}
          text={`${name} will be removed from this computer. You can download it again later.${isSelected ? ' It is in use now: choose another model afterwards.' : ''}`}
          onCancel={() => setIsConfirming(false)}
          onConfirm={() => {
            setIsConfirming(false);
            onDelete();
          }}
        />
      )}
    </div>
  );
}
