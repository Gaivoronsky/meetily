# Speakers in saved meetings

Meetily can find who said what in a recorded meeting. It runs on your device after the meeting; there are no speaker labels while recording.

## Use

1. Open a saved meeting and select **Identify speakers...** in the **...** menu of the header.
2. Select the number of people if you know it. Automatic detection sometimes finds too many.
3. Select **Start**. The recording is transcribed again, so the current transcript is replaced. A name stays with the speaker who has most of the same times as before. The first use downloads 36 MB of models.

Every speaker gets a color and a label above the transcript. Select the label to give a name, or to merge two labels that are the same person. Names are used in the transcript, in copied text, in `transcripts.json`, and in the text that the summary model receives.

For an imported recording, import it first and then open it.

## Automatically after a recording

Turn on **Settings > Recording > Identify speakers after recording**. It is off by default and needs **Save audio recordings**.

- The meeting opens at once with the text from the recording. The text with speakers replaces it when it is ready; 17 minutes of audio took about 40 seconds on an Apple silicon Mac. **Skip** keeps the current text.
- The number of people is always detected, so an extra speaker may need to be merged.
- The model and languages are those of the recording. Cloud transcription providers are not supported.
- An automatic summary waits for the speakers. If you leave the meeting page before that, the summary starts when you open the meeting again.
- A new recording interrupts the work. It starts again after the recording, the newest meeting first.
- If it fails, the text does not change. Work that is not finished when you quit the app is not continued; use **Identify speakers...** in the menu.

## Accuracy

Measured on three public [AMI](https://groups.inf.ed.ac.uk/ami/corpus/) meetings (ES2004a, IS1009a, TS3003a; four people each, headset microphones, English) with TinyASR and the manual annotation:

| Number of people | Words given to the right speaker, where one person talks |
| --- | --- |
| Detected | 95.1–99.5% (found 5, 7 and 4 people) |
| Selected | 97.8–99.5% |

Similar voices, people talking at the same time, and very short remarks are the usual mistakes. Other languages and distant microphones were not measured.

## How it works

Speech is split into turns (pyannote segmentation 3.0), voices are compared (3D-Speaker CAM++), and similar ones are grouped into speakers. TinyASR reports when each word was said, so its text is split between speakers by word. For Whisper and Parakeet the audio is cut where the speaker changes.

Voice embeddings exist only while a recording is processed. The database stores a number for the speaker of every line and the names you give.

| Part | Location |
| --- | --- |
| Audio to speaker turns | [diarization/](../frontend/src-tauri/src/diarization/) |
| Turns to words and segments | [assign.rs](../frontend/src-tauri/src/diarization/assign.rs) |
| Models and checksums | [models.rs](../frontend/src-tauri/src/diarization/models.rs) |
| Names and merging | [speaker.rs](../frontend/src-tauri/src/database/repositories/speaker.rs) |
| Automatic work after a recording | [speakerQueue.ts](../frontend/src/lib/speakerQueue.ts), [SpeakerQueueContext.tsx](../frontend/src/contexts/SpeakerQueueContext.tsx) |
| Interface | [SpeakerBar.tsx](../frontend/src/components/MeetingDetails/SpeakerBar.tsx), [RetranscribeDialog.tsx](../frontend/src/components/MeetingDetails/RetranscribeDialog.tsx) |

## Credits

The part that turns audio into speaker turns is ported from [Meetily pull request 833](https://github.com/Zackriya-Solutions/meetily/pull/833) by Noah Passalacqua (MIT License). Models: [pyannote segmentation 3.0](https://huggingface.co/pyannote/segmentation-3.0) (MIT) and [3D-Speaker CAM++](https://github.com/modelscope/3D-Speaker) (Apache-2.0), in ONNX exports from the sherpa-onnx project.
