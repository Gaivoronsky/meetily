# Speakers

Meetily can find who said what in a recorded meeting. It runs on your device after the meeting. While recording, the live transcript only tells your side from the other one, and [roughly the others](#the-others-while-recording) if you want that.

## Use

1. Open a saved meeting and select **Identify speakers...** in the **...** menu of the header.
2. Select the number of people if you know it. Automatic detection sometimes finds too many.
3. Select **Start**. The recording is transcribed again, so the current transcript is replaced. A name stays with the speaker who has most of the same times as before. The first use downloads 36 MB of models.

Every speaker gets a color and a label above the transcript. Select the label to give a name, or to merge two labels that are the same person. If [titles and names of the calendar](CALLS.md#calendar) are used for recordings, the invited people are offered there. Names are used in the transcript, in copied text, in `transcripts.json`, and in the text that the summary model receives. A [dictation](DICTATION.md#history) with speakers has the same labels.

For an imported recording, import it first and then open it.

## You and the others in a call

The recording of a call keeps what your microphone heard and what the computer played apart, next to the usual sound, see [MEETINGS.md](MEETINGS.md#sound-of-a-meeting). So your voice is not compared with the others: what the microphone heard is one speaker, called **You** until you give a name, and only the others are told apart. If you and somebody else speak at the same time, both are written down, because the text of each side comes from its own sound. Two remarks can then have the same time, and the one that began first stands first.

If the others came from loudspeakers, the microphone heard them again. Meetily takes this echo out before it writes down what you said. If the loudspeakers are as loud as you, words that you say at the same time can still be missing. With headphones hardly anything is lost. If two of the others speak at once, they are in one sound, and only the louder one is understood.

- If others spoke in your room too, turn off **I was alone at the microphone** in the window of **Identify speakers...**. Then all voices of the mixed sound are compared and written down, and nobody is "You" by himself. After a recording the speakers are found as if you were alone.
- **You** is also in copied text, in saved files and in what the summary model gets. Give your name before you send them to somebody.
- All voices are compared, as before, if there was no call, if the others said very little, and in recordings that have only the mixed sound: older and imported ones, and meetings with such a part.

## Automatically after a recording

Turn on **Settings > Recording > Identify speakers after recording**. It is off by default and needs **Save audio recordings**. As long as it is off, the page of a meeting that was just recorded offers it above the transcript: for this meeting, or after every recording. The cross closes this offer for good. There is no offer if [a company](MEETINGS.md#let-a-company-write-every-meeting) writes every meeting, because the text would be replaced.

- The meeting opens at once with the text from the recording. The text with speakers replaces it when it is ready; 17 minutes of audio took about 40 seconds on an Apple silicon Mac. **Skip** keeps the current text.
- The number of people is always detected, so an extra speaker may need to be merged.
- The model and languages are those of the recording. The sound goes to no company, unless you choose one for [a meeting](MEETINGS.md#retranscribe-with-a-model-of-a-company) or for [every meeting](MEETINGS.md#let-a-company-write-every-meeting). It writes only the words then.
- An automatic summary waits for the speakers. If you leave the meeting page before that, the summary starts when you open the meeting again. If you accept the offer above the transcript, it does not wait: it has begun by then, with the text without speakers.
- A new recording interrupts the work. It starts again after the recording, the newest meeting first.
- If it fails, the text does not change. Work that is not finished when you quit the app is not continued; use **Identify speakers...** in the menu.

## While recording

The live transcript says **You** for what the microphone has heard, **Others** for what the computer has played, and **You and others** for a phrase with both. The labels appear as soon as the computer has played a voice. Before that, and in a meeting in one room, there are none, because everybody speaks into the same microphone.

Meetily only compares how loud the two sounds are, so the labels are sides and not people: a colleague next to you is "You" too, and everybody in the call is "Others", unless they are [told apart](#the-others-while-recording). With loudspeakers the microphone hears the others again, and Meetily takes care that this does not become "You". What you say while they speak can be missed instead, and is then a part of "Others". Any other voice from the computer, such as a video, is "Others" too. When it is not clear who is heard, for example a voice over music, the line says **Unknown speaker**.

The labels are only for reading along. They are not in the recording window, in copied text or in any file, and the saved meeting does not have them: there they would look like two people, and a summary would take them for that. A saved meeting has speakers only when you identify them. These come from the sound of the whole recording and not from the labels.

### The others while recording

**Settings > Recording > Tell the others apart while recording** names the others in the live transcript **Speaker 1**, **Speaker 2** and so on, in the order in which they spoke first. It is off by default, and a change counts from the next recording on. It needs the same 36 MB of models as **Identify speakers...**; the settings offer the download, and without them the live text says **Others** as before.

This is rough. Every finished line of the others is taken for one voice and compared once with the voices so far. The name comes a moment after the text.

- A line stays **Others** if it is shorter than one and a half seconds, if it seems to have two voices, or if it is not clear whose voice it is. Somebody new gets a number only with a line of three seconds or more.
- A name that was shown keeps its person. Only if two of them turn out to be the same person, both get the older number.
- At most seven people get a number.
- Lines are left out if the computer is busy. The recording and its text come first.
- You cannot give names during the recording, and the saved meeting does not have these numbers. **Identify speakers...** is more exact, because it hears the whole recording, and can number them in another way.

How often these names are right was not measured.

## Accuracy

Measured on three public [AMI](https://groups.inf.ed.ac.uk/ami/corpus/) meetings (ES2004a, IS1009a, TS3003a; four people each, headset microphones, English) with TinyASR and the manual annotation:

| Number of people | Words given to the right speaker, where one person talks |
| --- | --- |
| Detected | 95.1–99.5% (found 5, 7 and 4 people) |
| Selected | 97.8–99.5% |

Similar voices, people talking at the same time, and very short remarks are the usual mistakes. Other languages and distant microphones were not measured. These meetings have one mixed sound.

Both sides of a call were measured with made-up calls and TinyASR: voices of macOS in English and Russian, saved with the second track, and the echo of loudspeakers in a small room added by calculation. In the lines about talking over, most of what the user says is said while others speak. The numbers are the words that were understood and given to the right side, for the user and for the others:

| Call | From the mixed sound | From both sounds apart |
| --- | --- | --- |
| In turns, headphones | 98%, 99% | 98%, 100% |
| In turns, loudspeakers | 98%, 97% | 98%, 100% |
| In turns, loudspeakers as loud as the user | 98%, 35% | 98%, 100% |
| Talking over, headphones | 38%, 62% | 98%, 100% |
| Talking over, loudspeakers | 42%, 57% | 96%, 99% |
| Talking over, loudspeakers as loud as the user | 11%, 10% | 70%, 100% |
| Real people of two AMI meetings as the others, loudspeakers | 89%, 49% | 97%, 94% |

Of single words like "yes" that the user said between the remarks of the others, 81% were understood from the mixed sound, and 86% from both sounds apart.

Real rooms and other microphones were not measured.

## How it works

Speech is split into turns (pyannote segmentation 3.0), voices are compared (3D-Speaker CAM++), and similar ones are grouped into speakers. TinyASR reports when each word was said, so its text is split between speakers by word. For Whisper, Parakeet and Cohere the audio is cut where the speaker changes.

In a call only the sound of the computer goes through these steps. In the sound of the microphone every tone is compared with the computer, ten seconds after ten seconds: how late the echo is, and how loud it usually is. What is not much louder than that is taken out. Where a voice is left (Silero VAD), and not only a faint rest of the others, the user speaks. Then both sounds are transcribed apart, and the remarks are put in the order in which they began.

While a recording runs, only the last two steps are done, line after line, on a thread of its own, on macOS with a low priority. Of a line at most the first and the last five seconds are used. If its likeness to the mean of a voice is 0.5 or more, it belongs to that voice; under 0.35 for all of them it is somebody new. Two voices whose means have a likeness of 0.7 become one.

Voice embeddings exist only while a recording runs or is processed. The database stores a number for the speaker of every line and the names you give.

| Part | Location |
| --- | --- |
| Sides of a running recording | [sources.rs](../frontend/src-tauri/src/audio/sources.rs), `liveSpeakers` in [speakers.ts](../frontend/src/lib/speakers.ts) |
| The others of a running recording | [live.rs](../frontend/src-tauri/src/diarization/live.rs), `withLiveSpeaker` in [speakers.ts](../frontend/src/lib/speakers.ts), [LiveSpeakersRow.tsx](../frontend/src/components/Settings/LiveSpeakersRow.tsx) |
| Audio to speaker turns | [diarization/](../frontend/src-tauri/src/diarization/) |
| Both sides of a call, and the echo | [user.rs](../frontend/src-tauri/src/diarization/user.rs), [echo.rs](../frontend/src-tauri/src/diarization/echo.rs), [tracks.rs](../frontend/src-tauri/src/audio/tracks.rs) |
| Turns to words and segments | [assign.rs](../frontend/src-tauri/src/diarization/assign.rs) |
| Models and checksums | [models.rs](../frontend/src-tauri/src/diarization/models.rs) |
| Names and merging | [speaker.rs](../frontend/src-tauri/src/database/repositories/speaker.rs) |
| Automatic work after a recording | [speakerQueue.ts](../frontend/src/lib/speakerQueue.ts), [SpeakerQueueContext.tsx](../frontend/src/contexts/SpeakerQueueContext.tsx) |
| Interface | [SpeakerBar.tsx](../frontend/src/components/MeetingDetails/SpeakerBar.tsx), [SpeakerOffer.tsx](../frontend/src/components/MeetingDetails/SpeakerOffer.tsx), [RetranscribeDialog.tsx](../frontend/src/components/MeetingDetails/RetranscribeDialog.tsx) |

## Credits

The part that turns audio into speaker turns is ported from [Meetily pull request 833](https://github.com/Zackriya-Solutions/meetily/pull/833) by Noah Passalacqua (MIT License). Models: [pyannote segmentation 3.0](https://huggingface.co/pyannote/segmentation-3.0) (MIT) and [3D-Speaker CAM++](https://github.com/modelscope/3D-Speaker) (Apache-2.0), in ONNX exports from the sherpa-onnx project.
