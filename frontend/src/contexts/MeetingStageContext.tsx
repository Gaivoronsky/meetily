'use client';

import React, { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react';
import { usePathname } from 'next/navigation';
import { useSidebar } from '@/components/Sidebar/SidebarProvider';
import { RecordingStatus, useRecordingState } from '@/contexts/RecordingStateContext';
import { useSpeakerJob, useSpeakerQueue } from '@/contexts/SpeakerQueueContext';
import type { LightMood } from '@/lib/meetingLight';
import { canVeil, type Facts, follow, type Followed, HOME, isFinishing, type PageWork, WAITS, waitsFor } from '@/lib/meetingStage';
import type { SpeakerJobStatus } from '@/lib/speakerQueue';
import { SpeakersAPI } from '@/lib/speakers';
import { isMotionReduced } from '@/lib/utils';
import { shownAnswer, VoicesAPI } from '@/lib/voices';

/** Somebody whom Tandem has recognized in the meeting. The key gives them the color that they have on its page */
export type Recognized = { key: string; name: string };

export interface MeetingStage {
  mood: LightMood;
  progress: number;
  /** Another number: somebody was recognized */
  flash: number;
  /** The page is hidden, and this is shown instead */
  veil: { caption: string; names: Recognized[]; meetingId: string | null; job: SpeakerJobStatus | null } | null;
  /** The light fills the window and the page comes out of it. The veil is there until the end of that */
  isRising: boolean;
  isSidebarHidden: boolean;
  /** Whether a summary that the user asks for now gets the veil. Otherwise its panel has to tell how it goes */
  canVeil: boolean;
  /** Until this recording is over */
  showSidebar: () => void;
  /** The veil goes, the work goes on */
  showText: () => void;
  /** For the page of the open meeting. Null when it closes */
  report: (work: PageWork | null) => void;
  /** True once, for the page that comes out of the light with a summary that was just written */
  takeSummaryShown: (meetingId: string) => boolean;
}

/** Outside of the provider nothing happens, and nothing is veiled */
export const MeetingStageContext = createContext<MeetingStage>({
  mood: 'off', progress: 0, flash: 0, veil: null, isRising: false, isSidebarHidden: false, canVeil: false,
  showSidebar() {}, showText() {}, report() {}, takeSummaryShown: () => false,
});

export const useMeetingStage = () => useContext(MeetingStageContext);

/** So long each name is told */
const NAME_MS = 1600;
/** The light has gone out then, see `fade` in lib/meetingLight.ts */
const FADE_MS = 3000;

const NOBODY: { names: Recognized[]; newest: Recognized | null } = { names: [], newest: null };

const isVisible = () => document.visibilityState === 'visible';

/** Whom Tandem has recognized in a meeting. Names like "You" belong to nobody, and the user can have a real one in its place */
async function namesIn(meetingId: string): Promise<Recognized[]> {
  try {
    const [speakers, answers] = await Promise.all([SpeakersAPI.list(meetingId), VoicesAPI.answers(meetingId)]);
    return speakers.flatMap((speaker) => (
      speaker.name && speaker.person_id && !shownAnswer(speaker, answers)?.is_user ? [{ key: speaker.key, name: speaker.name }] : []
    ));
  } catch (error) {
    console.error('Failed to load who was recognized:', error);
    return [];
  }
}

/** Those who were recognized in this meeting, one after the other, and who is told now. They stay until `isFollowing` ends */
function useNames(meetingId: string | null, isFollowing: boolean) {
  const [told, setTold] = useState(NOBODY);
  const [flash, setFlash] = useState(0);
  useEffect(() => {
    if (!meetingId) return;
    let isOver = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const tellNext = (names: Recognized[], count: number) => {
      const newest = names[count - 1] ?? null;
      setTold({ names: names.slice(0, count), newest });
      if (newest === null) return;
      setFlash((number) => number + 1);
      timer = setTimeout(() => tellNext(names, count + 1), NAME_MS);
    };
    void namesIn(meetingId).then((names) => { if (!isOver) tellNext(names, 1); });
    return () => {
      isOver = true;
      clearTimeout(timer);
    };
  }, [meetingId]);
  useEffect(() => { if (!isFollowing) setTold(NOBODY); }, [isFollowing]);
  return { ...told, flash };
}

/**
 * What the window shows while a meeting is recorded and processed: the light, and the veil over the page of a new meeting, or
 * of one whose summary the user waits for.
 * It only looks at the work, which goes on below it as always. The rules are in lib/meetingStage.ts.
 */
export function MeetingStageProvider({ children }: { children: React.ReactNode }) {
  const { status, isRecording, isPaused } = useRecordingState();
  const { currentMeeting } = useSidebar();
  const path = usePathname();
  const [work, report] = useState<PageWork | null>(null);
  const [followed, setFollowed] = useState<Followed | null>(null);
  const [wasRecorded, setWasRecorded] = useState(false);
  const [isSidebarWanted, setIsSidebarWanted] = useState(false);
  const [now, setNow] = useState(0);
  const [isFading, setIsFading] = useState(false);
  /** Comes out of the light with a new summary */
  const newSummaryRef = useRef<string | null>(null);

  // After a reload nobody has told the status of a recording that goes on
  const isRecorded = status === RecordingStatus.RECORDING || (isRecording && !isFinishing(status));
  // Before the recording is saved this is still the meeting before
  const isKnown = status === RecordingStatus.COMPLETED || status === RecordingStatus.IDLE;
  const savedId = isKnown && currentMeeting && currentMeeting.id !== 'intro-call' ? currentMeeting.id : null;
  const job = useSpeakerJob(work?.meetingId ?? savedId);
  const isStopSeen = wasRecorded && isFinishing(status) && isVisible();
  const facts: Facts = { status, isStopSeen, path, savedId, job, work, now };

  // While rendering: with an effect the page, or the sidebar, would be there for a moment
  const next = follow(followed, facts);
  if (next !== followed) setFollowed(next);
  if (isRecorded !== wasRecorded) {
    setWasRecorded(isRecorded);
    setIsSidebarWanted(false);
  }

  const { isVeiled = false, isAsked = false, isRising = false } = followed ?? {};
  useEffect(() => {
    if (!isVeiled || isRising) return;
    const timer = setInterval(() => setNow((seconds) => seconds + 1), 1000);
    return () => clearInterval(timer);
  }, [isVeiled, isRising]);

  const queue = useSpeakerQueue();
  // The end of a job is told in a message, unless the veil tells it
  const veiledId = isVeiled && !isAsked ? followed?.meetingId ?? null : null;
  useEffect(() => { queue?.setVeiled(veiledId); }, [queue, veiledId]);

  const followedRef = useRef(followed);
  followedRef.current = followed;
  const waitsUntil = followed && waitsFor(followed, facts);
  useEffect(() => {
    if (!waitsUntil) return;
    const timer = setTimeout(() => {
      const last = followedRef.current;
      if (!last) return;
      const isReady = waitsUntil === 'end' && last.isVeiled && isVisible();
      if (isReady && !isMotionReduced()) {
        setFollowed({ ...last, isRising: true });
        return;
      }
      const isOver = isReady || last.isRising;
      // Whoever has asked for the summary finds it open, also if they were in another program when it was ready
      if (isOver || (waitsUntil === 'end' && last.isAsked && last.isVeiled)) newSummaryRef.current = last.hasSummary ? last.meetingId : null;
      if (isOver) setIsFading(true);
      setFollowed(null);
    }, WAITS[waitsUntil]);
    return () => clearTimeout(timer);
  }, [waitsUntil]);

  useEffect(() => {
    if (!isFading) return;
    const timer = setTimeout(() => {
      setIsFading(false);
      newSummaryRef.current = null;
    }, FADE_MS);
    return () => clearTimeout(timer);
  }, [isFading]);

  // Not while the light rises: the last words stay then
  const comparedId = followed?.wasCompared && isVeiled && !isRising && !job ? followed.meetingId : null;
  const { names, newest, flash } = useNames(comparedId, followed !== null);

  const showSidebar = useCallback(() => setIsSidebarWanted(true), []);
  const showText = useCallback(() => setFollowed((last) => last && { ...last, isVeiled: false, isRising: false }), []);
  const takeSummaryShown = useCallback((meetingId: string) => {
    const isNew = newSummaryRef.current === meetingId;
    if (isNew) newSummaryRef.current = null;
    return isNew;
  }, []);

  const isLive = path === HOME && isRecorded;
  const mood: LightMood = isRising ? 'rise'
    : followed && isVeiled ? followed.part
      : isLive && !isPaused ? 'voice'
        : followed ? 'strip'
          : isFading ? 'fade' : 'off';
  const isSidebarHidden = (isLive && !isSidebarWanted) || isVeiled;
  const hasRoom = canVeil(facts);
  const progress = followed?.progress ?? 0;
  const meetingId = followed?.meetingId ?? null;
  const caption = newest === null ? followed?.caption ?? '' : `This sounds like ${newest.name}`;
  const stage = useMemo<MeetingStage>(() => ({
    mood, progress, flash, isRising, isSidebarHidden, canVeil: hasRoom, showSidebar, showText, report, takeSummaryShown,
    veil: isVeiled ? { caption, names, meetingId, job } : null,
  }), [mood, progress, flash, isRising, isSidebarHidden, hasRoom, showSidebar, showText, takeSummaryShown, isVeiled, caption, names, meetingId, job]);

  return <MeetingStageContext.Provider value={stage}>{children}</MeetingStageContext.Provider>;
}
