# Speakers

Meetily can find who said what in a recorded meeting. It runs on your device after the meeting. While recording, the live transcript only tells your side from the other one.

## Use

1. Open a saved meeting and select **Identify speakers...** in the **...** menu of the header.
2. Select the number of people if you know it. Automatic detection sometimes finds too many.
3. Select **Start**. The recording is transcribed again, so the current transcript is replaced. A name stays with the speaker who has most of the same times as before. The first use downloads 36 MB of models.

Every speaker gets a color and a label above the transcript. Select the label to give a name, or to merge two labels that are the same person. If [titles and names of the calendar](CALLS.md#calendar) are used for recordings, the invited people are offered there. Names are used in the transcript, in copied text, in `transcripts.json`, and in the text that the summary model receives. A [dictation](DICTATION.md#history) with speakers has the same labels.

For an imported recording, import it first and then open it.

## You and the others in a call

The recording of a call keeps what your microphone heard and what the computer played apart, next to the usual sound, see [MEETINGS.md](MEETINGS.md#sound-of-a-meeting). So your voice is not compared with the others: what the microphone heard is one speaker, called **You** until you give a name, and only the others are told apart. If they came from loudspeakers, the microphone heard them again; Meetily compares how loud both sounds were, and does not take that for you. If you and somebody else speak at the same time, the words belong to the louder one.

- If others spoke in your room too, turn off **I was alone at the microphone** in the window of **Identify speakers...**. Then all voices are compared, and nobody is "You" by himself. After a recording the speakers are found as if you were alone.
- **You** is also in copied text, in saved files and in what the summary model gets. Give your name before you send them to somebody.
- All voices are compared, as before, if there was no call, if the others said very little, and in recordings that have only the mixed sound: older and imported ones, and meetings with such a part.

## Automatically after a recording

Turn on **Settings > Recording > Identify speakers after recording**. It is off by default and needs **Save audio recordings**.

- The meeting opens at once with the text from the recording. The text with speakers replaces it when it is ready; 17 minutes of audio took about 40 seconds on an Apple silicon Mac. **Skip** keeps the current text.
- The number of people is always detected, so an extra speaker may need to be merged.
- The model and languages are those of the recording. Cloud transcription providers are not supported.
- An automatic summary waits for the speakers. If you leave the meeting page before that, the summary starts when you open the meeting again.
- A new recording interrupts the work. It starts again after the recording, the newest meeting first.
- If it fails, the text does not change. Work that is not finished when you quit the app is not continued; use **Identify speakers...** in the menu.

## While recording

The live transcript says **You** for what the microphone has heard, **Others** for what the computer has played, and **You and others** for a phrase with both. The labels appear as soon as the computer has played a voice. Before that, and in a meeting in one room, there are none, because everybody speaks into the same microphone.

Meetily only compares how loud the two sounds are, so the labels are sides and not people: a colleague next to you is "You" too, and everybody in the call is "Others". With loudspeakers the microphone hears the others again, and Meetily takes care that this does not become "You". What you say while they speak can be missed instead, and is then a part of "Others". Any other voice from the computer, such as a video, is "Others" too. When it is not clear who is heard, for example a voice over music, the line says **Unknown speaker**.

The labels are only for reading along. They are not in the recording window, in copied text or in any file, and the saved meeting does not have them: there they would look like two people, and a summary would take them for that. A saved meeting has speakers only when you identify them. These come from the sound of the whole recording and not from the labels.

## Accuracy

Measured on three public [AMI](https://groups.inf.ed.ac.uk/ami/corpus/) meetings (ES2004a, IS1009a, TS3003a; four people each, headset microphones, English) with TinyASR and the manual annotation:

| Number of people | Words given to the right speaker, where one person talks |
| --- | --- |
| Detected | 95.1–99.5% (found 5, 7 and 4 people) |
| Selected | 97.8–99.5% |

Similar voices, people talking at the same time, and very short remarks are the usual mistakes. Other languages and distant microphones were not measured. These meetings have one mixed sound. How well the user is found in a call was only tested with made-up voices, echoes and noise.

## How it works

Speech is split into turns (pyannote segmentation 3.0), voices are compared (3D-Speaker CAM++), and similar ones are grouped into speakers. TinyASR reports when each word was said, so its text is split between speakers by word. For Whisper and Parakeet the audio is cut where the speaker changes.

In a call only the sound of the computer goes through these steps. The turns of the user are the moments where the microphone has a voice (Silero VAD) that is louder than the noise and than the usual echo of the others. The text always comes from the mixed sound.

Voice embeddings exist only while a recording is processed. The database stores a number for the speaker of every line and the names you give.

| Part | Location |
| --- | --- |
| Sides of a running recording | [sources.rs](../frontend/src-tauri/src/audio/sources.rs), `liveSpeakers` in [speakers.ts](../frontend/src/lib/speakers.ts) |
| Audio to speaker turns | [diarization/](../frontend/src-tauri/src/diarization/) |
| The user of a call | [user.rs](../frontend/src-tauri/src/diarization/user.rs), [tracks.rs](../frontend/src-tauri/src/audio/tracks.rs) |
| Turns to words and segments | [assign.rs](../frontend/src-tauri/src/diarization/assign.rs) |
| Models and checksums | [models.rs](../frontend/src-tauri/src/diarization/models.rs) |
| Names and merging | [speaker.rs](../frontend/src-tauri/src/database/repositories/speaker.rs) |
| Automatic work after a recording | [speakerQueue.ts](../frontend/src/lib/speakerQueue.ts), [SpeakerQueueContext.tsx](../frontend/src/contexts/SpeakerQueueContext.tsx) |
| Interface | [SpeakerBar.tsx](../frontend/src/components/MeetingDetails/SpeakerBar.tsx), [RetranscribeDialog.tsx](../frontend/src/components/MeetingDetails/RetranscribeDialog.tsx) |

## Credits

The part that turns audio into speaker turns is ported from [Meetily pull request 833](https://github.com/Zackriya-Solutions/meetily/pull/833) by Noah Passalacqua (MIT License). Models: [pyannote segmentation 3.0](https://huggingface.co/pyannote/segmentation-3.0) (MIT) and [3D-Speaker CAM++](https://github.com/modelscope/3D-Speaker) (Apache-2.0), in ONNX exports from the sherpa-onnx project.
