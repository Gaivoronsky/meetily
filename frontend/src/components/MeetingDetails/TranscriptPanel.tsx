"use client";

import { useRef } from 'react';
import { AlertCircle, AudioLines, Loader2 } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { VirtualizedTranscriptView } from '@/components/VirtualizedTranscriptView';
import { useMeetingAttendees } from '@/hooks/useMeetingAttendees';
import type { Person, Who } from '@/lib/people';
import type { MeetingSpeaker } from '@/lib/speakers';
import type { VoiceActions, VoiceAnswer } from '@/lib/voices';
import type { TranscriptSegmentData } from '@/types';
import { SpeakerBar } from './SpeakerBar';
import { SpeakerOffer } from './SpeakerOffer';
import { SpeakerProgress } from './SpeakerProgress';

interface TranscriptPanelProps {
  meetingId: string;
  title: string;
  /** Where the recording is */
  folderPath?: string | null;
  /** Too short to tell anybody apart */
  isShort: boolean;
  segments: TranscriptSegmentData[];
  speakers: MeetingSpeaker[];
  /** Null until they are loaded */
  people: Person[] | null;
  /** What Tandem says about the voices of the speakers. Null as long as that is not known */
  answers: VoiceAnswer[] | null;
  voices: VoiceActions;
  onNameSpeaker: (key: string, who: Who) => Promise<boolean>;
  onRenamePerson: (id: string, name: string) => Promise<boolean>;
  onMergeSpeakers: (fromKey: string, intoKey: string) => Promise<boolean>;
  /** The first lines are being read again, for example after new speakers */
  isLoading: boolean;
  /** They could not be read again */
  error: string | null;
  onRetry: () => Promise<void>;
  hasMore: boolean;
  isLoadingMore: boolean;
  loadMoreFailed: boolean;
  totalCount: number;
  loadedCount: number;
  onLoadMore: () => void;
  /** The line that is played */
  heardId: string | null;
  /** The line that the address leads to, or a task beside the text */
  shownId: string | null;
  /** Another number for going there again */
  shownTimes?: number;
  /** Missing without a recording */
  onPlayFrom?: (second: number) => void;
}

export function TranscriptPanel({
  meetingId,
  title,
  folderPath,
  isShort,
  segments,
  speakers,
  people,
  answers,
  voices,
  onNameSpeaker,
  onRenamePerson,
  onMergeSpeakers,
  isLoading,
  error,
  onRetry,
  hasMore,
  isLoadingMore,
  loadMoreFailed,
  totalCount,
  loadedCount,
  onLoadMore,
  heardId,
  shownId,
  shownTimes,
  onPlayFrom,
}: TranscriptPanelProps) {
  const attendees = useMeetingAttendees(meetingId);
  // A new search for speakers writes all lines anew. The same key is somebody else then, so an open window must not go on
  // with it. While the lines are read again there are none for a moment.
  const firstLine = useRef<string>();
  firstLine.current = segments[0]?.id ?? firstLine.current;
  return (
    <div className="flex h-full min-w-0 flex-col">
      <SpeakerProgress meetingId={meetingId} />
      <SpeakerOffer meetingId={meetingId} title={title} folderPath={folderPath} isUseful={!isShort && !segments.some(({ speaker }) => speaker)} />
      <SpeakerBar
        key={firstLine.current}
        speakers={speakers} attendees={attendees} people={people ?? undefined} answers={answers ?? undefined} voices={voices}
        onName={onNameSpeaker} onRenamePerson={onRenamePerson} onMerge={onMergeSpeakers}
      />
      <div className="min-h-0 flex-1">
        <VirtualizedTranscriptView
          segments={segments}
          speakers={speakers}
          disableAutoScroll
          hasMore={hasMore}
          isLoadingMore={isLoadingMore}
          loadMoreFailed={loadMoreFailed}
          totalCount={totalCount}
          loadedCount={loadedCount}
          onLoadMore={onLoadMore}
          heardId={heardId}
          shownId={shownId}
          shownTimes={shownTimes}
          onPlayFrom={onPlayFrom}
          emptyState={isLoading ? (
            <p role="status" className="flex items-center justify-center gap-2 text-sm">
              <Loader2 className="size-3.5 animate-spin" /> Loading the transcript...
            </p>
          ) : error ? (
            <>
              <AlertCircle aria-hidden="true" strokeWidth={1.5} className="mx-auto mb-3 size-8 text-ink-faint" />
              <p role="alert" className="mb-3 text-sm font-medium text-ink">{error}</p>
              <Button variant="secondary" onClick={() => void onRetry()}>Try again</Button>
            </>
          ) : (
            <>
              <AudioLines aria-hidden="true" strokeWidth={1.5} className="mx-auto mb-3 size-8 text-ink-faint" />
              <p className="text-sm font-medium text-ink">No transcript</p>
              <p className="mt-1 text-sm">Nothing was transcribed in this meeting.</p>
            </>
          )}
        />
      </div>
    </div>
  );
}
