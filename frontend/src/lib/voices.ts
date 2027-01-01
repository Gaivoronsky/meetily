import { invoke } from '@tauri-apps/api/core';
import { toast } from 'sonner';
import { isSameName, type Person, personNamed } from '@/lib/people';
import type { MeetingSpeaker, SeenMeeting } from '@/lib/speakers';
import { errorText } from '@/lib/utils';

// Voices of people, matching src-tauri/src/voices/commands.rs

/** What is said about the voice of a speaker of a meeting */
export interface VoiceAnswer {
  speaker_key: string;
  person_id: string;
  /** Of this person, as it is now */
  name: string;
  /**
   * - `named`: the speaker has this name from Tandem, and the user has not confirmed it.
   * - `ask`: Tandem asks whether the speaker is this person. A question is no name, so only the label above the transcript
   *   and its window show it.
   * - `also`: the same, but another speaker is this person already.
   * - `refused`: the user has said no. Never shown, see `personMeant`.
   */
  state: 'named' | 'ask' | 'also' | 'refused';
  /** The name stands in place of "You" */
  is_user: boolean;
}

/** `yes` and `no` fit `named` and `ask`, `both` and `no` fit `also` */
export type Reply = 'yes' | 'both' | 'no';

/** A sample of a voice */
export interface KnownVoice {
  id: string;
  person_id: string;
  /** null after the meeting was deleted */
  meeting_id: string | null;
  /** Of the speech that it was made from */
  seconds: number;
}

/** A sample on the page of its person */
export interface VoiceSample {
  id: string;
  /** null after the meeting was deleted */
  meeting_id: string | null;
  /** Of the meeting, also if that is deleted */
  title: string;
  /** When the meeting began: RFC 3339 in local time, or null if the date is unknown */
  date: string | null;
  /** Of the speech that it was made from */
  seconds: number;
}

/** A meeting that can give a sample of a person. Whether its sound is good enough is known only when it is tried */
export interface MeetingForVoice {
  id: string;
  title: string;
  /** Like `VoiceSample.date` */
  started: string | null;
}

/** Of one person. Rust deletes the oldest one if there are more, see `MOST_SAMPLES` in repositories/voice.rs */
export const MOST_SAMPLES = 10;

export type Somebody = Pick<Person, 'id' | 'name'>;

/** What the window of a speaker can do with voices, and what it has to know for that */
export interface VoiceActions {
  /** Whether the meeting has its recording. True also as long as nobody knows */
  hasSound: boolean;
  /** What Tandem says about the voices is still being loaded. Not any more if that has failed */
  areAnswersLoading: boolean;
  /** Whether another sample of this person takes the place of the oldest one */
  isFull: (personId: string) => boolean;
  /** Says whether it worked */
  answer: (key: string, personId: string, reply: Reply) => Promise<boolean>;
  /** After an answer that has worked. `person` is whom the user has meant, if that is known */
  remember: (key: string, person?: Somebody) => void;
}

export const VoicesAPI = {
  /** Of everybody. Those of one person are together, the best one first */
  list: () => invoke<KnownVoice[]>('get_voices'),
  answers: (meetingId: string) => invoke<VoiceAnswer[]>('get_voice_answers', { meetingId }),
  /** Gives the speakers as they are after it. `CHANGED_MEANWHILE` is the error if the answer does not fit any more. */
  answer: (seen: SeenMeeting, speakerKey: string, personId: string, answer: Reply) => (
    invoke<MeetingSpeaker[]>('answer_voice', { ...seen, speakerKey, personId, answer })
  ),
  /** Whether it is the first voice of all. The error is the reason why it was not saved. */
  remember: (meetingId: string, personId: string) => invoke<boolean>('remember_voice', { meetingId, personId }),
  /** Of one person, the best one first */
  samples: (personId: string) => invoke<VoiceSample[]>('get_person_voices', { id: personId }),
  /** With a recording and without a sample of this person, the newest first */
  meetingsFor: (personId: string) => invoke<MeetingForVoice[]>('get_meetings_for_voice', { id: personId }),
  /** The whole sample or its first 8 seconds, as a WAV. An error while something is recorded or a dictation listens */
  sound: (id: string, whole: boolean) => invoke<ArrayBuffer | number[]>('get_voice_sound', { id, whole }),
  remove: (id: string) => invoke<void>('delete_voice', { id }),
  /** The people stay */
  removeAll: () => invoke<void>('delete_all_voices'),
};

/**
 * What the user sees about the voice of a speaker. Not what was refused, and not what does not fit the speaker: after a
 * change the answers come a moment later.
 */
export function shownAnswer({ key, name, person_id: id }: MeetingSpeaker, answers: VoiceAnswer[]): VoiceAnswer | undefined {
  return answers.find(({ speaker_key, person_id, state }) => (
    speaker_key === key && (state === 'named' ? person_id === id : state !== 'refused' && !name)
  ));
}

/** "Anna?" or "Also Anna?" */
export const questionOf = ({ name, state }: VoiceAnswer) => `${state === 'also' ? 'Also ' : ''}${name}?`;

/** The people who are other speakers of the meeting. `isGuess`: only Tandem says so. Rust joins nobody with these, and takes them last. */
export function othersHere(speaker: MeetingSpeaker, speakers: MeetingSpeaker[], answers: VoiceAnswer[]) {
  const others = speakers.flatMap((other) => (
    other.key !== speaker.key && other.name && other.person_id
      ? [{ key: other.key, id: other.person_id, name: other.name.trim(), seconds: other.seconds, isGuess: shownAnswer(other, answers)?.state === 'named' }]
      : []
  ));
  return [...others.filter(({ isGuess }) => !isGuess), ...others.filter(({ isGuess }) => isGuess)];
}

interface PeopleOfMeeting {
  speakers: MeetingSpeaker[];
  /** Missing until they are loaded */
  people?: Person[];
  answers?: VoiceAnswer[];
}

/**
 * Whom Rust takes for a name that is typed for a speaker, see `find_or_add_near` in person.rs. An unchanged name stays the
 * same person. Of several people with one name whoever Tandem asks about here comes first, and whoever the user has refused
 * here comes last. Nothing for somebody new.
 */
export function personMeant(name: string, speaker: MeetingSpeaker, { speakers, people = [], answers = [] }: PeopleOfMeeting): Somebody | undefined {
  const { key, name: before, person_id: id } = speaker;
  if (id && before && isSameName(name, before)) return { id, name: before.trim() };
  const said = answers.filter(({ speaker_key }) => speaker_key === key);
  const asked = said.find((answer) => (answer.state === 'ask' || answer.state === 'also') && isSameName(answer.name, name));
  if (asked) return { id: asked.person_id, name: asked.name };
  const isRefused = ({ id }: Somebody) => said.some(({ person_id, state }) => state === 'refused' && person_id === id);
  const all: Somebody[] = [...othersHere(speaker, speakers, answers), ...people];
  return personNamed(name, all.filter((one) => !isRefused(one))) ?? personNamed(name, all.filter(isRefused));
}

/** Of clean speech. `LEAST_SPEECH` in fingerprint.rs is the same and decides: the page only knows the length of the lines */
const LEAST_SECONDS = 10;

/** Why a voice cannot be remembered, as far as the page knows before it is tried */
export function whyNotRemembered(hasSound: boolean, seconds: number): string | null {
  if (!hasSound) return 'The voice cannot be remembered without a recording.';
  return seconds < LEAST_SECONDS ? `The voice cannot be remembered from less than ${LEAST_SECONDS} seconds of speech.` : null;
}

/** Before a voice is saved */
export const askFirst = (name: string) => `The voice stays on this computer. Ask ${name} first.`;

/** The same beside Yes, which does two things */
export const yesRemembers = (name: string) => `Yes also remembers this voice, on this computer. Ask ${name} first.`;

/** After one of these two, if the person has `MOST_SAMPLES` */
export const OLDEST_GOES = ' The oldest sample goes when you add another.';

export const rememberedText = (name: string) => `Tandem knows the voice of ${name} now`;

const FIRST_VOICE = 'first-voice-remembered';

/** The first voice of all is told by SpeakerQueueProvider, which knows whether new meetings get speakers at all. */
export function onFirstVoice(tell: (name: string) => void): () => void {
  const listener = (event: Event) => tell((event as CustomEvent<string>).detail);
  window.addEventListener(FIRST_VOICE, listener);
  return () => window.removeEventListener(FIRST_VOICE, listener);
}

/**
 * Saves a sample of this person from a meeting. That takes up to half a minute, and the user reads the result on whichever
 * page they are then. True if it was saved.
 */
export async function rememberVoice(meetingId: string, { id, name }: Somebody): Promise<boolean> {
  try {
    const isFirst = await VoicesAPI.remember(meetingId, id);
    if (isFirst) window.dispatchEvent(new CustomEvent(FIRST_VOICE, { detail: name }));
    else toast.success(rememberedText(name));
    return true;
  } catch (error) {
    // Some reasons are long, and the user can be busy with something else by now
    toast.error(`Could not remember the voice of ${name}`, { description: errorText(error), duration: 15_000 });
    return false;
  }
}
