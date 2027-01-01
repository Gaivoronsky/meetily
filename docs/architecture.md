# Architecture

Tandem is a desktop application built with [Tauri](https://tauri.app/). The core is written in Rust, the interface with Next.js, and on macOS the windows over other programs in SwiftUI. It needs no service beside it.

## High-Level Architecture Diagram

```mermaid
graph TD
    subgraph User Interface
        A[Next.js Frontend]
    end

    subgraph "Core Logic (Rust)"
        B[Tauri Core]
        C[Audio Engine]
        D[Transcription Engine]
        E[Database]
        F[Summary Engine]
    end

    A -- Tauri Commands --> B
    B -- Manages --> C
    B -- Manages --> D
    B -- Manages --> E
    B -- Manages --> F
```

## Component Details

### Frontend (Next.js)

*   The main window: meetings, transcripts, dictations and settings. It also collects the live transcript and saves a meeting after a recording.
*   Communicates with the Rust core through Tauri's command system.

### Backend (Rust Core)

*   **Tauri Core:** Manages the window, handles events, and gives the frontend its commands.
*   **Audio Engine:** Captures audio from the microphone and system, processes it, and prepares it for transcription.
*   **Transcription Engine:** Uses local speech-to-text models (Whisper, Parakeet, TinyASR or Cohere Transcribe) to transcribe the captured audio. Whisper can use a [graphics card](GPU_ACCELERATION.md), the others run on the processor.
*   **Database:** A local SQLite database that stores meeting metadata, transcripts, people, what their voices are like, summaries, tasks and dictations. The sound is in files. On macOS the API keys are not in it but in the [login keychain](DICTATION.md#api-keys).
*   **Summary Engine:** Asks a language model for the summary, and then for the [tasks](#tasks): a built-in one, Ollama, the user's Claude Code, or a company or server with a key. See [summary/](../frontend/src-tauri/src/summary/).

## Frontend and Native Communication

The interface and the core talk through Tauri commands and events.

- Frontend code calls Rust commands with `invoke` from `@tauri-apps/api/core`. Command registration lives in [lib.rs](../frontend/src-tauri/src/lib.rs); implementations delegate to the relevant Rust service.
- Rust emits events through Tauri, and frontend listeners update React state. Check the current command arguments and event payloads before changing either side of the interface.
- [SidebarProvider.tsx](../frontend/src/components/Sidebar/SidebarProvider.tsx) manages meeting navigation and summary polling, and uses the recording-state context. Preserve the existing state ownership rather than introducing a second source of truth.
- [MeetingStageContext.tsx](../frontend/src/contexts/MeetingStageContext.tsx) decides whether the page, the sidebar and the light are seen while a meeting is recorded and processed, see [The Light over a Meeting](#the-light-over-a-meeting).

## Audio Pipeline

[pipeline.rs](../frontend/src-tauri/src/audio/pipeline.rs) receives asynchronous microphone and system-audio chunks, converts input to mono, resamples when necessary, and buffers samples for mixing.

The mixed audio has two consumers with different requirements:

- **Recording:** mixed audio is sent to [recording_saver.rs](../frontend/src-tauri/src/audio/recording_saver.rs), which uses incremental saving and tracks recording metadata and transcript segments. The two sounds go with it as they were before mixing, and become a second track of the file, see [tracks.rs](../frontend/src-tauri/src/audio/tracks.rs). Everything that decodes a meeting takes the first track.
- **Transcription:** [phrases.rs](../frontend/src-tauri/src/audio/phrases.rs) finds the phrases for the transcription workers with [vad.rs](../frontend/src-tauri/src/audio/vad.rs), at 16 kHz. Silence filtering must not remove audio from the recording output.

Before the two sounds are mixed, [sources.rs](../frontend/src-tauri/src/audio/sources.rs) remembers how loud each of them was. That tells "You" from "Others" in the live transcript, see [SPEAKERS.md](SPEAKERS.md#while-recording), and changes nothing of the sound. If the user wants it, [live.rs](../frontend/src-tauri/src/diarization/live.rs) gets a copy of the finished lines of the others and tells their voices apart. It never holds up the transcription.

The microphone is brought to the usual loudness of speech before that, see `LoudnessNormalizer` in [audio_processing.rs](../frontend/src-tauri/src/audio/audio_processing.rs). Only what stands out from the noise of the room is measured for it. Otherwise a quiet room would become as loud as a voice, and the first word after it would be cut off at the top.

The input-processing target is 48 kHz; VAD-selected transcription segments are sent at 16 kHz. Timing and buffering settings belong to the implementation, so inspect the current code rather than assuming a fixed mixing-window duration. During shutdown, the pipeline drains its channel and flushes remaining speech before completing.

The two sounds are put next to each other by how much has come from each side. A window that is full waits up to 200 ms for the side that is behind: the devices never send at the same moment. Only then that side gets silence for the rest, which also moves everything that it sends later. Nobody waits for a side that has sent nothing for the whole window. On macOS the first chunk of a stream, which has the number 0, goes next to what the other side has sent last. Without that a side that begins later than the other would be heard up to 600 ms too early.

On macOS the sound of the computer comes from a tap, see [core_audio.rs](../frontend/src-tauri/src/audio/capture/core_audio.rs). It starts at once and sends silence until something plays, so a recording that begins in silence does not wait for the others. If a device sends nothing while nothing plays, the sound after it counts as the beginning of a stream. The output can change its sample rate during a recording, for example when the microphone of the same headset begins to work, so each chunk is read at the rate that the tap has then.

On Linux, [pulse_linux.rs](../frontend/src-tauri/src/audio/capture/pulse_linux.rs) captures microphone and system audio through the PulseAudio protocol, including on PipeWire. It dispatches pending mainloop events in bounded nonblocking bursts, sleeping only when idle, so capture can keep up without starving sample delivery or stop checks.

### A pause

On Windows and Linux the devices go on while a recording is paused, and what they send is thrown away. On macOS [pause.rs](../frontend/src-tauri/src/audio/pause.rs) closes both, so that the orange dot goes and the Mac may sleep:

- `pause_recording` and `resume_recording` only change the state, and nobody waits for a device. `keep_following` runs after each of them and makes the devices fit to the state, until they do. So the last press of the button counts, also if the devices are slow.
- After the pause both streams are made anew, as at the start of a recording: the microphone first, because a headset can change the sample rate of the sound that it plays. The other one does not wait longer than 5 seconds for a device that is slow. That one is taken when it is there.
- If the microphone does not open, `trigger_mic_fallback_to_default` looks for another one, as for a microphone that was disconnected. If there is no other one, or if the sound of the computer does not come back, the page says so.
- As long as a device is missing, `keep_following` tries it again until the next pause: after 2 seconds, and then more and more rarely, up to once a minute. The device monitor would not do that, because the device is still there.
- Whoever opens or closes a device of a running recording holds `changing`: a pause, its end, and the change of a lost microphone. The lock of the recording is never held meanwhile. A pause does not wait for a device that is still opening: the other one goes off at once, and that one as soon as it is there.
- The time of the recording goes on with the first sound after the pause, so that it stays that of the file. The clock of the recording window counts on its own, so it is told to stand still until then. The loudness of the microphone goes on as it was before.
- The device monitor rests, because no device can be lost.

### Phrases

Models lose short words, and TinyASR most of all: it has a VAD of its own, which needs some sound around a word. So a meeting gets the same care as a [dictation](../frontend/src-tauri/src/dictation/speech.rs):

- A loud moment in a pause that the VAD has missed, such as a short “yes”, belongs to the phrase near it. In a whole recording it can also stand alone, but only TinyASR gets it then: the others have no VAD, and can invent words for a door.
- In the live text a phrase of three seconds ends with its pause. A shorter one waits a second longer for the next words, unless the other side of a call says them. No sound is in two phrases, and the time of each is that of its sound.
- After the recording, and for an import, TinyASR gets parts of less than six seconds together with their neighbours, half a second apart. It tells when each word was said, so every word goes back to its part. Sometimes it misses a whole part between others, so each of them is heard alone too, and the text with clearly more counts. Longer parts stay alone, because each can have its own language.
- [engine.rs](../frontend/src-tauri/src/tinyasr_engine/engine.rs) puts 0.3 seconds of silence around everything that TinyASR gets.

Measured with TinyASR and synthetic speech in Russian and English: 80 recordings of 58 minutes together, 3330 words, mostly in phrases of one to five words, with silence and noise of different loudness before and during them, over music, and with two people who answer each other at once.

| Words that were lost or wrong | Before | Now |
| --- | --- | --- |
| Live text | 362 (10.9%) | 262 (7.9%) |
| Live text, in a noisy room | 114 of 398 (29%) | 100 of 398 (25%) |
| Whole recording | 188 (5.6%) | 92 (2.8%) |

The gain depends on the words: with two lists of phrases the live text had 14% and 45% fewer mistakes than before. Nothing was written for twelve minutes in which nobody speaks. Real rooms and voices were not measured.

For audio changes, start in the relevant subsystem:

- Device discovery and platform configuration: [devices/](../frontend/src-tauri/src/audio/devices/).
- Stream capture and platform integration: [capture/](../frontend/src-tauri/src/audio/capture/) and [stream.rs](../frontend/src-tauri/src/audio/stream.rs).
- Recording lifecycle: [recording_manager.rs](../frontend/src-tauri/src/audio/recording_manager.rs) and [recording_commands.rs](../frontend/src-tauri/src/audio/recording_commands.rs).
- Mixing and speech segmentation: [pipeline.rs](../frontend/src-tauri/src/audio/pipeline.rs), [phrases.rs](../frontend/src-tauri/src/audio/phrases.rs) and [vad.rs](../frontend/src-tauri/src/audio/vad.rs).
- Provider dispatch and transcript emission: [transcription/](../frontend/src-tauri/src/audio/transcription/).

## Parts of a Recording

[incremental_saver.rs](../frontend/src-tauri/src/audio/incremental_saver.rs) saves the sound of a running recording in parts of half a minute, `.checkpoints/audio_chunk_000.mp4` and so on, and [checkpoints.rs](../frontend/src-tauri/src/audio/checkpoints.rs) joins them to `audio.mp4`. Until that file is whole the parts are the only sound of the meeting, so these rules hold for everything that touches them:

- A file gets its name only when it is whole and has reached the disk, see `give_name`. Before that a part ends with `.part`, and the recording is `.audio.mp4.part`, which `find_audio_file` does not take for sound. A crash, a power failure or a full disk leaves nothing that looks like a recording. If the disk does not take a file, a part stays in the memory for the next attempt, and the parts of a recording stay where they are.
- FFmpeg ends with success also if it could not read a part, and leaves out its sound. So the boxes of every part are checked before, and the length of the result after that. A part that is damaged or missing stops everything, because the lines after it would be at the wrong times. Only a damaged last one is left out: older versions gave a part its name while it was written. It becomes `end-of-the-sound.mp4` beside the recording, which `find_audio_file` never takes for one, and which goes along when a meeting is continued.
- `remove` is the only function that deletes parts, and it refuses if `audio.mp4` has less sound than they have, or if a damaged last one cannot be moved out of their folder. The recovery in [useTranscriptRecovery.ts](../frontend/src/hooks/useTranscriptRecovery.ts) asks for it after the meeting is saved, and only if there is a recording.
- One task writes the parts. At the stop it is awaited, and it ends when the pipeline does: after a full disk minutes of sound can be encoded at once, and what is said meanwhile waits in its channel.
- FFmpeg runs in the folder of the parts and gets only their names. The path has the title of the meeting, and an apostrophe in it would end the name in the list of FFmpeg.

If the parts could not be joined at the end, `find_meeting_sound` in [player.rs](../frontend/src-tauri/src/audio/player.rs) does it when the page of the meeting asks for its sound, and answers after that. It goes one meeting after the other, and takes the meeting with `MeetingInUse`, as a transcription does. [join.rs](../frontend/src-tauri/src/audio/join.rs) does it for both parts of a continued meeting. `find_audio_file` finds nothing before that, also if an older version of Tandem has left a half-written `audio.mp4`.

## Playing a Recording

The page of a meeting plays its recording with an `<audio>` element from the address `recording://localhost/<ID of the meeting>`, which [player.rs](../frontend/src-tauri/src/audio/player.rs) answers. It looks for the folder in the database, so no path comes from the page, and nothing but the sound of a meeting can be asked for. The scheme is in `media-src` of the CSP in [tauri.conf.json](../frontend/src-tauri/tauri.conf.json), and not in `connect-src`: scripts cannot read the bytes.

A recording can have hundreds of MB, so it never goes through the memory as a whole. WebKit asks for ranges of bytes, and every answer has the status 206. A range with an end is answered whole up to 16 MB: WebKit does not ask for the rest of it, and without all of the tables of an MP4 file nothing plays. For a recording of eight hours one of them has 5.4 MB. A range without an end gets 1 MB at a time. For `.webm` WebKit asks without a range, so such a file is given only if it has at most 16 MB.

A recording with a [second track](MEETINGS.md#sound-of-a-meeting) is heard once: that track is not enabled in the file, and AVFoundation leaves it off.

A recording is put together from parts of half a minute, and the encoder adds some silence to each, for which there is no place in the times of the file. A player leaves it out. So does [decoder.rs](../frontend/src-tauri/src/audio/decoder.rs), see `Borders`: otherwise the lines of a new transcription would come 4.5 seconds too late after an hour.

The wave shows how loud each part of the first track is. FFmpeg decodes it at 8 kHz and with a low priority, about two hours of sound in 4 seconds on an M-series Mac, and only the loudness of each tenth of a second stays in the memory. The result is in `.wave.json` next to the recording, with the name, the size and the time of the file that it belongs to.

[usePlayer.ts](../frontend/src/hooks/usePlayer.ts) plays the sounds of meetings, dictations and samples of voices. It knows which element is heard, and stops it for another one, at the events `recording-starting`, `dictation-starting` and `live-dictation`, and when its page goes. `dictation-starting` comes before the microphone is opened. If the dictation does not begin after all, `dictation-cancelled` follows.

## The Light over a Meeting

While a meeting is recorded and processed, the main window has a [light](DESIGN.md#light) at its lower edge. After the stop a veil in place of the page [tells what is done](MEETINGS.md#after-the-stop), and also while somebody waits for a summary that [they have asked for](MEETINGS.md#the-page-of-a-meeting). Both only look at the work: stopping, saving, queueing and summarizing go on as without them.

| Part | Location |
| --- | --- |
| The rules, without a clock. `follow` gives the next state, `tell` the words and the progress, `waitsFor` what is waited for | [meetingStage.ts](../frontend/src/lib/meetingStage.ts) |
| The facts, the clock and the names. The only place that decides what is seen | [MeetingStageContext.tsx](../frontend/src/contexts/MeetingStageContext.tsx) |
| The light, the page above it and the veil | `Stage` in [MeetingLight/](../frontend/src/components/MeetingLight/) |

The facts are the status of the recording, the path, the job of the meeting in the queue of [speakerQueue.ts](../frontend/src/lib/speakerQueue.ts), and what the [page of the meeting](../frontend/src/app/meeting-details/page.tsx) reports about itself: that it is not decided yet whether there is something to do, that a summary is written, that the user has asked for it and waits (`isAsked`), or that something has failed. New work after a recording has to be in one of them. Otherwise the light ends before it.

- **The page under the veil stays mounted**, because Home saves the meeting and the page of the meeting starts its summary. It is `inert` and has `visibility: hidden`.
- **The veil comes** when a recording stops that Home shows in a visible window. If another page is open, nothing is veiled, and there is only the strip.
- **It also comes with a click on Summary** in a meeting that has none. It begins anew then, and waits for nothing but the summary: what is done with the text goes on below it and is told by the page. `canVeil` says whether there is room for it. During a recording there is none, and while a company gets the sound the page has to show the button that refuses it. So the page opens the panel instead, which says how it goes.
- **It ends with the rise** when nothing has been left to do for 0.4 seconds, because two kinds of work do not always touch. If the window cannot be seen then, or with reduced motion, there is no rise.
- **It ends at once** if another page or another meeting is open, if the recording is discarded or the next one begins, and if the meeting cannot be saved or loaded, or the summary that was asked for cannot be written. It does not wait for ever either: 8 seconds for the page of a saved meeting, and 20 seconds for a page that does not say what it does.
- **The progress never goes back.** The text has the first quarter, the job the part up to 65%, and the summary the part up to 95%. One that was asked for has the whole way for itself. Nobody knows how long a text or a summary takes, so these two go by the time.

### Levels of the voices

The wave and the strip of a recording show how loud each side is. With `watch_recording_levels` the page switches that on, and as long as sound is recorded, the main window gets the event `recording-levels` every 100 ms, with `you` and `others` from 0 to 1. See [levels.rs](../frontend/src-tauri/src/recording_window/levels.rs) and [recordingLevels.ts](../frontend/src/lib/recordingLevels.ts), which switches it off when nobody listens any more, and while the window cannot be seen.

- The audio callback only keeps the loudest sample of each side, and never waits. The recording window has a copy of the sound of its own, and neither takes anything from the other.
- The noise of a room is silence. In a pause and after the end no levels come, also no last zero, so half a second without them is silence too.
- The levels are not logged and do not leave the app. What is dictated is not in them.

## Transcription and Model Management

Each engine holds one model at a time. Meetings use the one of the transcription settings, imports and [modes of dictation](DICTATION.md#voice-models) can ask for another one. All of them load theirs under the lifecycle lock in [common.rs](../frontend/src-tauri/src/audio/common.rs), and recordings and imports mark their engine there with `EngineInUse`. A dictation never replaces the model of a marked engine, see `get_engine_for_dictation` in [engine.rs](../frontend/src-tauri/src/audio/transcription/engine.rs).

Local speech recognition is implemented through the Whisper, Parakeet, [TinyASR](TINYASR.md) and [Cohere](COHERE.md) providers under [audio/transcription/](../frontend/src-tauri/src/audio/transcription/). Whisper model discovery, downloads, loading, and cached context are managed by [whisper_engine.rs](../frontend/src-tauri/src/whisper_engine/whisper_engine.rs).

The files of Whisper and of the built-in language models come from pinned Hugging Face revisions. A download has the name `<file>.part` until its size and SHA-256 are those that Hugging Face publishes, so the app can be closed at any time. A wrong file is deleted, and the message names it. A model that was there before, or that the user has put there, is not checked: it works as it is, and nothing deletes it by itself. See [model_files.rs](../frontend/src-tauri/src/model_files.rs), with the checksums in [config.rs](../frontend/src-tauri/src/config.rs) and [models.rs](../frontend/src-tauri/src/summary/summary_engine/models.rs).

The built-in language model runs in the helper process `llama-helper`. The app ends it when nobody has used it for the time of **Settings > Models > Keep the model ready** (macOS, 1 minute at first), on other systems after 5 minutes, see [sidecar.rs](../frontend/src-tauri/src/summary/summary_engine/sidecar.rs).

### Effort of the models

The efficiency cores of a Mac need about an eighth of the energy for the same work, and take six to eight times as long. So work for which nobody waits is calm, which means that it runs there, and all other work is fast. Every call of a model says which it is, see `Effort` in [effort/](../frontend/src-tauri/src/effort/mod.rs). On other systems all work is done as it comes.

| Work | Effort |
| --- | --- |
| Dictations, also from files, and their live text | Fast |
| The live text of a recording | Calm. It gets fast if another phrase waits, if half a second was not enough, or if the recording is over, and stays so until the phrase is written |
| The others who are [told apart](SPEAKERS.md#the-others-while-recording) while recording | Calm. It gets fast if another line waits, if three seconds were not enough, or if the recording is over, and stays so until the line is done |
| Text and speakers after a recording, [voices](#voices), imports, **Retranscribe...** | Fast, but calm in Low Power Mode. macOS is asked for each piece of the work, so a change counts at once |
| Whisper | None. It works on the graphics card |

- **Calm** threads have the QoS class `background`. While anybody waits for a model, all of them are lifted to the fast cores with an override, also in the middle of their work: a dictation can need the model that a phrase of the meeting has. So whatever waits for calm work holds an `Effort::need` meanwhile, or it waits for the efficiency cores. The needs are counted, see [threads.rs](../frontend/src-tauri/src/effort/threads.rs).
- **ONNX Runtime** lets its threads spin for some milliseconds after each piece of work. Here they sleep, see [onnx.rs](../frontend/src-tauri/src/effort/onnx.rs). The session of a large model has workers of its own, half as many threads as there are cores, through `effort::with_workers`. All others run on the thread that asks: the voice detector, the decoder and the preprocessor of Parakeet, and the voices while recording. `ensure_onnx_runtime_available` has to be called before a session is made, because the first one decides about this. All of this is only for macOS: elsewhere ONNX Runtime has its own threads, and they spin.
- **TinyASR** gets its threads from Grand Central Dispatch, four at most. Its own ones cannot be calm.

Measured on an M4 Max with 151 seconds of speech, in version 0.7.0 and since then. The texts and the speakers are the same.

| Work | 0.7.0 | Fast | Calm |
| --- | --- | --- | --- |
| Parakeet version 3, in pieces of 8 s | 105 J in 2.7 s | 51 J in 3.0 s | 7 J in 22 s |
| TinyASR | 37 J in 2.5 s | 32 J in 2.8 s | 4 J in 17 s |
| Cohere Transcribe 2 Nano | 168 J in 5.3 s | 145 J in 5.9 s | 19 J in 49 s |
| Speakers | 106 J in 6.3 s | 82 J in 6.9 s | 10 J in 44 s |
| Voice detector | 8.5 J in 0.41 s | 2.5 J in 0.44 s | 0.4 J in 2 s |

### Files of the models

Model directories and acceleration behavior depend on application configuration and the compiled backend. Read the current initialization and loading code instead of hardcoding storage paths or assuming a fallback without a graphics card. See the [build instructions](BUILDING.md) and [Graphics cards](GPU_ACCELERATION.md).

## People

The lines of a meeting have only a key for their speaker, such as `spk_0` in `transcripts.speaker`. A row of `meeting_speakers` gives a key its name in that meeting (`display_name`) and leads with `person_id` to the table `people`. A person is an ID and a name, and two can have the same one. See [person.rs](../frontend/src-tauri/src/database/repositories/person.rs) and [speaker.rs](../frontend/src-tauri/src/database/repositories/speaker.rs).

- `person_id` is empty for names that mean nobody, such as "You" and "Speaker 2", and after the person was deleted. `is_person` has the rule, which does not look at capitals. The migration that adds the people has the same one in SQL, and `isPerson` in [people.ts](../frontend/src/lib/people.ts) in the interface. The tests of all three have the same names.
- Whatever only needs a name reads `display_name`: files, summaries, the filter of the meetings and Claude. So a new name of a person is written into all rows of that person, in one transaction, and nothing of this changes when a person is deleted.
- What a person has said is not stored again. It is looked up in the lines of all meetings.

### The file with the text

`transcripts.json` in the folder of a recording is a copy of the text for the user. The app reads the database. The recorder and an import write the first one. From then on only `update_transcripts_json` in [commands.rs](../frontend/src-tauri/src/diarization/commands.rs) does it: after a speaker was named or merged, after a new transcription and after a meeting was continued, and in the background for all meetings of a person who has another name now. There is one lock for all of them. Whoever has it reads the lines and names only then, so two never write one file, and the last one has the newest names. Without the folder nothing is written.

### Speakers of a new text

If a meeting is transcribed again without a search for speakers, its old lines tell who speaks when. [retranscription.rs](../frontend/src-tauri/src/audio/retranscription.rs) reads them before the work begins and gives them to the new parts as turns, as if they had been found in the sound. So the same code cuts the new text where the speaker changed: by the words if the model tells their times, otherwise by the sound, see [assign.rs](../frontend/src-tauri/src/diarization/assign.rs).

- Where two old lines overlap, the shorter one counts.
- In a call each side has its own sound. `by_side` decides for each speaker, and not for each line, which side that is: the one whose new parts cover more of what this speaker has said. A line goes to the side of its speaker, or to the only side that says something at that time.
- An old line without a speaker is a turn too, with the key `UNKNOWN`. Otherwise its words would go to a neighbour. In a call it is one of the side whose new parts cover more of it, or of both if they cover the same.

The keys stay the same then, and a speaker without a line goes. After a search for speakers the keys mean other people, and `carry_names` gives name and person only to a new speaker who clearly is an old one: at the same times each of the two has more of the other than of anybody else, and it is at least 30 percent of what the old one said. The old names are read in the transaction that writes the new lines, after its first write: a name that is given while the meeting is transcribed again is not lost.

For a moment after that the page of the meeting still shows the old lines with the old keys. So whatever the user says about a speaker comes with the ID of a line that the page shows, see `Seen` in [speaker.rs](../frontend/src-tauri/src/database/repositories/speaker.rs). Each new text has other IDs: if the line is gone, nothing changes, and the page reads speakers and lines again.

### Voices

Tandem [recognizes people](SPEAKERS.md#voices) by samples of their voices. The code is in [voices/](../frontend/src-tauri/src/voices/), and the two tables are in [voice.rs](../frontend/src-tauri/src/database/repositories/voice.rs):

- `voices` has the samples: the person, the numbers of the voice, the model that has made them, and the meeting. If that is deleted, its title and date stay in the row. The sound is `voices/<ID>.wav` in the data folder.
- `voice_answers` has what is said about the voice of a speaker: `named` marks a name that Tandem has given, `ask` is a question, and `refused` is a no of the user. This is not in `meeting_speakers`, because whatever reads names there would take a question for a name.

The names come at the end of a job that looks for speakers:

1. The speakers are looked for, the text is written, and the new lines get their keys.
2. `heard` in [recognition.rs](../frontend/src-tauri/src/voices/recognition.rs) computes the voices of all whom the user has not named. That can take half a minute, and nothing is locked meanwhile. Without a sample, or with the switch off, nothing is read. Nor if the text of the recording stays and is older than version 0.6: its times can be behind the sound, and a voice would be made of what others say.
3. One transaction writes the new lines, carries the old names over, lets `name_known` compare the voices with the samples, and gives a user without a name the "You". `name_known` has a savepoint: an error there costs neither the text nor the names from before. The rules are in [matching.rs](../frontend/src-tauri/src/voices/matching.rs), which reads and writes nothing.

The search for speakers computes voices too, but they are not used for this. A sample is made later, when only the lines and the recording are there, and the user can have named or joined speakers since then. The user of a call is not in the search at all. And the limits hold only for voices that were made in the same way. So `voice_in` in [fingerprint.rs](../frontend/src-tauri/src/voices/fingerprint.rs) makes both from the lines and the sound. If the model or the way changes, the numbers of the samples are made again from their sounds.

A sample knows its person and its meeting, but not the key of the speaker, which is another one after each search. The answers have the key. So whatever changes keys or names changes them in the same transaction: a new text, joining two speakers, putting two people together, continuing a meeting. If the user says that a speaker is not this person, the sample from this meeting goes.

SQLite overwrites what it deletes (`secure_delete`), and what it needs for a moment is in memory and not in a file (`temp_store`), see [manager.rs](../frontend/src-tauri/src/database/manager.rs). Its log still has the old pages. So `voices::erased` deletes the sounds after the commit and then empties the log, and the next start finishes what did not work. All that takes samples away returns `Gone` with their IDs, and the compiler complains if nobody uses it.

Nothing with the numbers of a voice has `Debug`, so that it cannot get into a log. [promise.rs](../frontend/src-tauri/src/voices/promise.rs) has a made-up meeting with a sample, a name of Tandem, a question and a refusal. The tests of the server for Claude, the command line, the files of a recording and the log look for all of that. Whatever is new and gives a text to somebody needs such a test too.

## Tasks

[TASKS.md](TASKS.md) tells what the user sees. The code is in [tasks/](../frontend/src-tauri/src/tasks/), and the tables are in [task.rs](../frontend/src-tauri/src/database/repositories/task.rs):

- `tasks` has the text, the day, the time in the meeting and the line as it was then. A task without a meeting was written by the user. `is_kept` marks what the user has touched: written, changed, done, removed or put into Reminders. What is removed stays in the table, because the next search has to know it. Without a meeting no search can find it again, so it is deleted at the next start of the app.
- `task_people` has who does a task (`owner`) and for whom (`for`).
- `task_searches` has when the last search in a meeting has ended, and why it has failed, as a sentence for the user.

**Who somebody is now** is found when a task is read. As long as the speakers of a meeting are the same, the row has the key of the speaker, and name and person come from `meeting_speakers`. So a name that is given later is in the task too. Before the keys mean other people, `detach` writes down who it was, in the same transaction, and takes the key away. A key must never lead to somebody else. So whatever writes new speakers into `transcripts` has to call it, or `move_key` if the speaker is the same and only the key is another one. The user is marked with `is_user`, and stays the user also if that speaker gets another name.

**The search** is a request of its own after the summary, and not a part of it: it does not depend on the template, the language or what the user has changed in the summary, each task has a line, and a failure does not touch the summary. [find.rs](../frontend/src-tauri/src/tasks/find.rs) gives the model the numbered lines and reads a JSON array from its answer. The notes of the user have the time at the end of a line, `[75:12]` in the database and in the form of the lines in the request. What a model copies of these times is taken out of its answer. A model with a small context gets everything in parts, and the notes come first. So a task that was only in the notes gets its line from a later part. It runs after the summary is finished for the page, one for each meeting at a time, and holds an `Awake`. A model on this computer does one thing after another. So its search gives way to a summary, and the one after a summary also to a recording: it waits for the end, and a request that is running is stopped and made again. A search by a click does not wait for a recording. Imported sound has the moment of the import as its date, so its tasks get no day, only the words.

**Putting together** is one transaction in `put_together`. What was found before and not touched gives way to what is found now. If a new task is the same as one of these, it keeps its ID and the time when it was first found. If it is the same as one that the user has touched, it is left out. [same.rs](../frontend/src-tauri/src/tasks/same.rs) compares them by the beginnings of their words, the owner and the line, and reads and writes nothing. The nearer the lines, the less has to agree, but another name or another number always makes another task. If the meeting was deleted, or has other lines than those that the model has read, no task is saved. In the second case the panel says so, and the user can try again.

Every change sends the event `tasks-changed`, also one of a person, a speaker or a meeting that a task shows. The pages read the tasks again then.

**Reminders** are only written, in [Reminders.swift](../frontend/src-tauri/recording-window/Reminders.swift). macOS knows only full access for them. It needs the text `NSRemindersFullAccessUsageDescription` in [Info.plist](../frontend/src-tauri/Info.plist). The entitlement is the one of the calendars, because there is none for reminders. The identifier is kept in `tasks.reminder_id`, and nothing is read back with it.

## Folder of the Data

Most of what Tandem keeps is in `app_data_dir()`; [MEETINGS.md](MEETINGS.md#what-does-not-move) has what is not. On macOS the user can [move it](MEETINGS.md#folder-with-all-data). The usual folder is a symbolic link to the new one then, and nothing else in the code knows about it. A setting with the path would have to be read at every place that asks for the folder, and by the hooks of the agents and the server for Claude, whose command lines name the usual one. SQLite follows the link before it names its journal, so all programs share one, and files that are replaced as a whole are replaced in the folder, not the link itself.

The change happens in [data_place/](../frontend/src-tauri/src/data_place/), at the beginning of `run` in [lib.rs](../frontend/src-tauri/src/lib.rs), before the log, the settings or the database are opened. There is no window yet, so macOS shows the questions, see [question.rs](../frontend/src-tauri/src/data_place/question.rs). Beside the usual folder, whose name is the [identifier](BUILDING.md#another-identifier), are:

| File | Use |
| --- | --- |
| `io.github.gaivoronsky.tandem.place.json` | What the user wants, and what became of it. See [note.rs](../frontend/src-tauri/src/data_place/note.rs) |
| `io.github.gaivoronsky.tandem.lock` | The app has a shared lock on it as long as it runs. Who moves the data has it alone |
| `io.github.gaivoronsky.tandem.new` | The new folder or link, only during a change |
| `io.github.gaivoronsky.tandem (old data, <day>)` | The data from before a move. Only the user deletes it |
| `io.github.gaivoronsky.tandem (other data, <day>)` | The data from before the user has chosen other data. There is no copy of it |

The link alone says where the data is. So a change has one step that counts, and it can be interrupted at any time:

1. The note says `started`, with all names that are needed to go on.
2. The database is locked against everybody, with the locks of SQLite itself, after its journal was written back. If somebody has it open, the change fails.
3. The files are copied, as clones on the same disk. The copy has the file `NOT FINISHED.txt` from its beginning.
4. The copy is checked: the names and sizes of all files, `PRAGMA integrity_check`, and the number of rows in every table. It is written to the disk with `F_FULLFSYNC`. Then the old folder must be as it was at the beginning, and `NOT FINISHED.txt` goes.
5. **The link changes**, in one step: `renamex_np` with `RENAME_SWAP` exchanges it with the folder, or `rename` replaces the link from before.
6. The old folder gets its new name, if it has not got it with the step before, and the note says `done`.

If the user chooses data that is there already, nothing is copied. A folder with “old data” or “other data” in its name gets another one just before step 5, because the user is told to delete old data. If the change fails, it gets its name back.

If the note still says `started` at the next start, `conclude` in [moving.rs](../frontend/src-tauri/src/data_place/moving.rs) looks at the link. If it leads to the new place, step 6 is done again. Otherwise nothing has changed, and what was copied is deleted. After a change Tandem looks for the folder again, so a disk that goes in the middle of it brings the question of the start too. The same question comes if the database has migrations that this version does not know: sqlx refuses it, and the app would end. Only a folder that is empty or has `NOT FINISHED.txt` is ever deleted. A copy that was complete, but is not used, stays, and the user learns where it is.

The other programs of Tandem call `data_place::check` before they read, so that they do not say that there are no meetings when a disk is missing. [tests.rs](../frontend/src-tauri/src/data_place/tests.rs) stops each kind of change after each step. All places are parameters there, and no test uses the real folder.

## Names from Before

The app was called Meetily, and people have used it under that name. What other programs know it by has stayed: the program `meetily` in the app, the name of the item in the keychain, files in the data folder, the folder `Meetily` for templates, the keys of `localStorage`, the extension and older connections `meetily` in Claude, and links with `meetily://`. With a new name there an app that is built with [its old identifier](BUILDING.md#another-identifier) would begin with nothing or lose a connection.

The identifier was `com.meetily.ai` too, that of the original project. Since version 0.6, the first one to download, it is `io.github.gaivoronsky.tandem`. The code takes it only from the configuration. An app with a new identifier is a new app for macOS, with its own data, keys and permissions.

What the app writes into places of the user has the new name, and what is there under the old one is still known: the folder of the recordings, the folder `Meetily` for moved data, the command in `~/.local/bin`, and the files of coding agents. At the start [moved.rs](../frontend/src-tauri/src/moved.rs) looks for the command, the hooks and the file for opening at login that lead to a place where the app is not any more. A [test](../frontend/tests/lib/name.test.ts) finds the old name in everything that is read, and lists where it has to be.

## Two Apps on One Mac

The original app and Tandem, or two Tandems with different identifiers, can be on one Mac. What has the identifier in its name or its path is separate: the data folder and its lock, the item in the keychain, the permissions, the memory of the web view, the socket for coding agents and the check that the app is open only once. The rest has the same name for all of them:

| What | What happens |
| --- | --- |
| Opening at login (`Tandem.plist`), the command `tandem`, the plugins for OpenCode, Pi and DeepSeek Harness | They belong to the app that they start. As long as it is there, another one neither replaces nor deletes them, and says so when the user switches them on. See `other_app` in [moved.rs](../frontend/src-tauri/src/moved.rs) and [install.rs](../frontend/src-tauri/src/agents/install.rs) |
| Hooks in the settings of the other agents, connections in Claude Code | Each one names its data folder, so both can stand there |
| The extension in Claude Desktop | One for all: the last one counts |
| Links with `tandem://` | macOS chooses the app |
| The folder of the recordings | Every meeting gets a new folder, also in the same minute with the same name |
| The microphone | What another Tandem records is never taken for a call, see [macos.rs](../frontend/src-tauri/src/call_detection/macos.rs) |
| Templates of summaries | Shared |
| Settings of the notifications (`notifications.json`) | Shared. Tandem uses only whether a start and an end are told. It leaves the other fields as they are, and writes those that are missing with their former defaults: the original app cannot read the file without them. See [settings.rs](../frontend/src-tauri/src/notifications/settings.rs) |
| An update | It takes the place of the app that has asked for it, and only if it has the same identifier |
| Data | The folder of another app is refused, see [target.rs](../frontend/src-tauri/src/data_place/target.rs). Its database could not be read by that app any more. [A copy](MEETINGS.md#meetings-of-another-app) is taken |

## Updates

An app that was made for a release can find a new version and put it into its place, see [UPDATES.md](UPDATES.md). The code is in [updates/](../frontend/src-tauri/src/updates/), and only for macOS. `is_there` asks the updater of Tauri whether the configuration has an address. Without one the commands answer nothing, and the page shows nothing. [release-macos.sh](../scripts/release-macos.sh) writes the address into what it builds.

**The look.** `every_day` has one timer, until a day after the last look and some minutes more. It does not wake the app to see whether it is time. The timer stands still while the Mac sleeps, so it is compared with the clock again when the window comes to the front. The time of a look is written into `updates.json` before the request. So a failure counts too, and if nothing can be written, nobody is asked. The updater of Tauri sends its own name and version as `User-Agent`, and that would tell roughly which Tandem it is. So the header is only `Tandem`.

An answer that is not 2xx is an error without a status for the updater (`ReleaseNotFound`). GitHub can have trouble then, or the latest release has no `latest.json`, as it was until 0.7.1. The daily look does not ask twice, and keeps what it has found before. If the user has clicked, a second request finds out which it is: a 404 means that there is no newer version, and anything else is an error that **Check now** shows. So is something that is no JSON, or other JSON.

**What must not be interrupted.** Whatever takes long holds an `Awake`, so that macOS does not slow it down. [awake.rs](../frontend/src-tauri/src/audio/awake.rs) keeps the list of their reasons, and `obstacle` takes the first one, after the recording and the dictation, which know it themselves. The dialog shows it as it is, such as “Downloading a model”. `Awake::while_waiting` is for waits that are no work. Some things are only in the memory of the page: what comes after a recording and has not begun yet, and a summary with changes that are not saved. The page tells them with [useUnfinished](../frontend/src/hooks/useUnfinished.ts), and `obstacle` asks for them last.

`install` asks for an obstacle before the download, after it, and again just before the exchange, because unpacking and the copy of the database take seconds. If there is one, everything stays as it was, and the archive waits for the next click. It asks once more after the exchange. If something has begun in that moment, the new version has its place already (`is_in_place`), and the old one goes on. It does not end by itself, perhaps an hour later. The next click only copies the database again and restarts. If the page goes, or is loaded again, the update is cancelled, as long as the apps have not changed their places.

**The replacement.** The updater downloads the archive into the memory and checks its signature there. Its address is in `latest.json`, which nobody has signed, so it has to be on the same server as that file. The updater does not install it. Its own way moves the old app into a temporary folder and then the new one into its place. If Tandem or the Mac ends in between, there is no app, and if the second step fails, the old one is deleted together with that folder. In [replace.rs](../frontend/src-tauri/src/updates/replace.rs) it goes like this:

1. The archive is unpacked into a hidden folder beside the app, on the same disk. The identifier, the version and the signature of the app have to be right: an old version has a good signature for its archive too, and `latest.json` itself has none. macOS has to be new enough for it (`LSMinimumSystemVersion`), or nobody could open it. Everything is written to the disk.
2. The database is copied, see below.
3. `renamex_np` with `RENAME_SWAP` exchanges both apps in one step. Only with the rights of the user: if they are not enough, Tandem has to be installed by hand. With the password of an administrator the files would be checked with the rights of the user, and any other program of this user could change them before they get the rights of the administrator.
4. Tandem ends in the usual way: `app.exit`, the question of [quit.rs](../frontend/src-tauri/src/quit.rs) if a recording has just begun, the helpers, the log of the database. The last thing is a small program in a process group of its own. It waits until Tandem is gone and lets macOS open the app.
5. The new version deletes the old app, which has been in the hidden folder until then.

`request_restart` of Tauri is not used. It starts the new program as a child of the old one, with the same arguments: after a start at login that would be without a window, and launchd would end it together with the old one.

**The copy of the database** is made by `VACUUM INTO`, which sees what is only in the log too, lets others go on writing, and leaves out what was deleted. It is in `before-update` in the data folder, which only this user can open. Until it is written and read as a whole it is called `before-update.part`, and only then it takes the place of an older one. Nothing that the user deletes may live on in it, above all no [voice](#voices):

- `voices::erased` deletes the copy first. If that happens while it is being made, `make` begins again.
- At every start `settle` looks for a copy, also if the update has not taken place. It deletes it when the database has no fault and not less in it. Otherwise the user is asked to look. Such a copy can be the only good one, so there is no update as long as it is there (`kept_copy`).
- If the database does not open at all, [not_open.rs](../frontend/src-tauri/src/database/not_open.rs) names the copy.

[tests.rs](../frontend/src-tauri/src/updates/tests.rs) runs a whole update from a server on the computer, with a key that is made up for the test.

## Settings Files

Most settings are small JSON files in the data folder. Those that Rust writes itself go to a temporary file first, so a crash leaves the old one whole. `tauri-plugin-store` writes its files directly.

A damaged file gets another name beside the new one, such as `calendar.json.damaged`, the defaults are used, and Tandem says once which settings that are and where the old file is. With the defaults Claude may read nothing, the calendar is not read, no call is recorded by itself, and Tandem does not look for updates before the user has answered again. The audio of recordings is saved again, also if that was switched off. If the disk does not give a file of Rust at the moment, it is left alone, and nothing is saved over it. What waits for calls and for meetings keeps to the settings that it has read before, and looks again. The files of the plugin are looked at before it reads them, because it begins empty and writes over a damaged file. If the disk does not give one of these at the moment, the plugin still writes over it. See [settings_files.rs](../frontend/src-tauri/src/settings_files.rs).

The recording window allows nothing and has a style and a place that people get used to. So its last readable settings are kept as `recording-window.json.last`, and come back instead of the defaults if the file is damaged. The last change can be missing then, and Tandem says so. The same goes for `tasks.json`: looking for tasks after a summary is on by default, and a damaged file must not switch it on again.

The settings, modes and vocabulary of dictation are not replaced by defaults. Nothing is saved over a damaged one, and the page of the dictations says so until it is repaired, see [store.rs](../frontend/src-tauri/src/dictation/store.rs). Without them no link controls it, and without the file of the script none runs.
