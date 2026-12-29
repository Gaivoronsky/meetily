# System Architecture

Meetily is a self-contained desktop application built with [Tauri](https://tauri.app/). It combines a Rust-based backend with a Next.js frontend into a single, efficient, and cross-platform application.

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

*   Provides the user interface for managing meetings, displaying transcriptions, and configuring the application.
*   Communicates with the Rust core through Tauri's command system.

### Backend (Rust Core)

*   **Tauri Core:** The heart of the application, responsible for managing the window, handling events, and exposing the Rust core to the frontend.
*   **Audio Engine:** Captures audio from the microphone and system, processes it, and prepares it for transcription.
*   **Transcription Engine:** Uses local speech-to-text models (Whisper, Parakeet, TinyASR or Cohere Transcribe) to transcribe the captured audio. It can be accelerated with a GPU.
*   **Database:** A local SQLite database that stores meeting metadata, transcripts, and summaries. On macOS the API keys are not in it but in the [login keychain](DICTATION.md#api-keys).
*   **Summary Engine:** Generates meeting summaries using various Large Language Models (LLMs), including local models via Ollama.

## Frontend and Native Communication

The supported application uses Tauri commands and events, not a separate FastAPI service. The Python/FastAPI, Docker, and standalone whisper-server code under `backend/` is an unsupported legacy archive.

- Frontend code calls Rust commands with `invoke` from `@tauri-apps/api/core`. Command registration lives in [lib.rs](../frontend/src-tauri/src/lib.rs); implementations delegate to the relevant Rust service.
- Rust emits events through Tauri, and frontend listeners update React state. Check the current command arguments and event payloads before changing either side of the interface.
- [SidebarProvider.tsx](../frontend/src/components/Sidebar/SidebarProvider.tsx) manages meeting navigation and summary polling, and uses the recording-state context. Preserve the existing state ownership rather than introducing a second source of truth.

## Audio Pipeline

[pipeline.rs](../frontend/src-tauri/src/audio/pipeline.rs) receives asynchronous microphone and system-audio chunks, converts input to mono, resamples when necessary, and buffers samples for mixing.

The mixed audio has two consumers with different requirements:

- **Recording:** mixed audio is sent to [recording_saver.rs](../frontend/src-tauri/src/audio/recording_saver.rs), which uses incremental saving and tracks recording metadata and transcript segments. The two sounds go with it as they were before mixing, and become a second track of the file, see [tracks.rs](../frontend/src-tauri/src/audio/tracks.rs). Everything that decodes a meeting takes the first track.
- **Transcription:** [vad.rs](../frontend/src-tauri/src/audio/vad.rs) selects speech segments and resamples them for the transcription workers. Silence filtering must not remove audio from the recording output.

Before the two sounds are mixed, [sources.rs](../frontend/src-tauri/src/audio/sources.rs) remembers how loud each of them was. That tells "You" from "Others" in the live transcript, see [SPEAKERS.md](SPEAKERS.md#while-recording), and changes nothing of the sound. If the user wants it, [live.rs](../frontend/src-tauri/src/diarization/live.rs) gets a copy of the finished lines of the others and tells their voices apart. It never holds up the transcription.

The input-processing target is 48 kHz; VAD-selected transcription segments are sent at 16 kHz. Timing and buffering settings belong to the implementation, so inspect the current code rather than assuming a fixed mixing-window duration. During shutdown, the pipeline drains its channel and flushes remaining speech before completing.

On Linux, [pulse_linux.rs](../frontend/src-tauri/src/audio/capture/pulse_linux.rs) captures microphone and system audio through the PulseAudio protocol, including on PipeWire. It dispatches pending mainloop events in bounded nonblocking bursts, sleeping only when idle, so capture can keep up without starving sample delivery or stop checks.

For audio changes, start in the relevant subsystem:

- Device discovery and platform configuration: [devices/](../frontend/src-tauri/src/audio/devices/).
- Stream capture and platform integration: [capture/](../frontend/src-tauri/src/audio/capture/) and [stream.rs](../frontend/src-tauri/src/audio/stream.rs).
- Recording lifecycle: [recording_manager.rs](../frontend/src-tauri/src/audio/recording_manager.rs) and [recording_commands.rs](../frontend/src-tauri/src/audio/recording_commands.rs).
- Mixing and speech segmentation: [pipeline.rs](../frontend/src-tauri/src/audio/pipeline.rs) and [vad.rs](../frontend/src-tauri/src/audio/vad.rs).
- Provider dispatch and transcript emission: [transcription/](../frontend/src-tauri/src/audio/transcription/).

## Transcription and Model Management

Each engine holds one model at a time. Meetings use the one of the transcription settings, imports and [modes of dictation](DICTATION.md#voice-models) can ask for another one. All of them load theirs under the lifecycle lock in [common.rs](../frontend/src-tauri/src/audio/common.rs), and recordings and imports mark their engine there with `EngineInUse`. A dictation never replaces the model of a marked engine, see `get_engine_for_dictation` in [engine.rs](../frontend/src-tauri/src/audio/transcription/engine.rs).

Local speech recognition is implemented through the Whisper, Parakeet, [TinyASR](TINYASR.md) and [Cohere](COHERE.md) providers under [audio/transcription/](../frontend/src-tauri/src/audio/transcription/). Whisper model discovery, downloads, loading, and cached context are managed by [whisper_engine.rs](../frontend/src-tauri/src/whisper_engine/whisper_engine.rs).

The files of Whisper and of the built-in language models come from pinned Hugging Face revisions. A download has the name `<file>.part` until its size and SHA-256 are those that Hugging Face publishes, so the app can be closed at any time. A wrong file is deleted, and the message names it. A model that was there before, or that the user has put there, is not checked: it works as it is, and nothing deletes it by itself. See [model_files.rs](../frontend/src-tauri/src/model_files.rs), with the checksums in [config.rs](../frontend/src-tauri/src/config.rs) and [models.rs](../frontend/src-tauri/src/summary/summary_engine/models.rs).

The built-in language model runs in the helper process `llama-helper`. The app ends it when nobody has used it for the time of **Settings > Models > Keep the model ready** (macOS, 1 minute at first), on other systems after 5 minutes, see [sidecar.rs](../frontend/src-tauri/src/summary/summary_engine/sidecar.rs).

Model directories and acceleration behavior depend on application configuration and the compiled backend. Use the current initialization and loading code as the source of truth rather than hardcoding storage paths or assuming runtime GPU fallback. See the [build instructions](BUILDING.md) and [GPU acceleration guide](GPU_ACCELERATION.md) for platform setup.

## Folder of the Data

Most of what Meetily keeps is in `app_data_dir()`; [MEETINGS.md](MEETINGS.md#what-does-not-move) has what is not. On macOS the user can [move it](MEETINGS.md#folder-with-all-data). The usual folder is a symbolic link to the new one then, and nothing else in the code knows about it. A setting with the path would have to be read at every place that asks for the folder, and by the hooks of the agents and the server for Claude, whose command lines name the usual one. SQLite follows the link before it names its journal, so all programs share one, and files that are replaced as a whole are replaced in the folder, not the link itself.

The change happens in [data_place/](../frontend/src-tauri/src/data_place/), at the beginning of `run` in [lib.rs](../frontend/src-tauri/src/lib.rs), before the log, the settings or the database are opened. There is no window yet, so macOS shows the questions, see [question.rs](../frontend/src-tauri/src/data_place/question.rs). Beside the usual folder are:

| File | Use |
| --- | --- |
| `com.meetily.ai.place.json` | What the user wants, and what became of it. See [note.rs](../frontend/src-tauri/src/data_place/note.rs) |
| `com.meetily.ai.lock` | The app has a shared lock on it as long as it runs. Who moves the data has it alone |
| `com.meetily.ai.new` | The new folder or link, only during a change |
| `com.meetily.ai (old data, <day>)` | The data from before a move. Only the user deletes it |
| `com.meetily.ai (other data, <day>)` | The data from before the user has chosen other data. There is no copy of it |

The link alone says where the data is. So a change has one step that counts, and it can be interrupted at any time:

1. The note says `started`, with all names that are needed to go on.
2. The database is locked against everybody, with the locks of SQLite itself, after its journal was written back. If somebody has it open, the change fails.
3. The files are copied, as clones on the same disk. The copy has the file `NOT FINISHED.txt` from its beginning.
4. The copy is checked: the names and sizes of all files, `PRAGMA integrity_check`, and the number of rows in every table. It is written to the disk with `F_FULLFSYNC`. Then the old folder must be as it was at the beginning, and `NOT FINISHED.txt` goes.
5. **The link changes**, in one step: `renamex_np` with `RENAME_SWAP` exchanges it with the folder, or `rename` replaces the link from before.
6. The old folder gets its new name, if it has not got it with the step before, and the note says `done`.

If the user chooses data that is there already, nothing is copied. A folder with “old data” or “other data” in its name gets another one just before step 5, because the user is told to delete old data. If the change fails, it gets its name back.

If the note still says `started` at the next start, `conclude` in [moving.rs](../frontend/src-tauri/src/data_place/moving.rs) looks at the link. If it leads to the new place, step 6 is done again. Otherwise nothing has changed, and what was copied is deleted. After a change Meetily looks for the folder again, so a disk that goes in the middle of it brings the question of the start too. The same question comes if the database has migrations that this version does not know: sqlx refuses it, and the app would end. Only a folder that is empty or has `NOT FINISHED.txt` is ever deleted. A copy that was complete, but is not used, stays, and the user learns where it is.

The other programs of Meetily call `data_place::check` before they read, so that they do not say that there are no meetings when a disk is missing. [tests.rs](../frontend/src-tauri/src/data_place/tests.rs) stops each kind of change after each step. All places are parameters there, and no test uses the real folder.

## Settings Files

Most settings are small JSON files in the data folder. Those that Rust writes itself go to a temporary file first, so a crash leaves the old one whole. `tauri-plugin-store` writes its files directly.

A damaged file gets another name beside the new one, such as `calendar.json.damaged`, the defaults are used, and Meetily says once which settings that are and where the old file is. With the defaults Claude may read nothing, the calendar is not read, and no call is recorded by itself. The audio of recordings is saved again, also if that was switched off. If the disk does not give a file of Rust at the moment, it is left alone, and nothing is saved over it. The files of the plugin are looked at before it reads them, because it begins empty and writes over a damaged file. If the disk does not give one of these at the moment, the plugin still writes over it. See [settings_files.rs](../frontend/src-tauri/src/settings_files.rs).

The recording window allows nothing and has a style and a place that people get used to. So its last readable settings are kept as `recording-window.json.last`, and come back instead of the defaults if the file is damaged. The last change can be missing then, and Meetily says so.

The settings, modes and vocabulary of dictation are not replaced by defaults. Nothing is saved over a damaged one, and the page of the dictations says so until it is repaired, see [store.rs](../frontend/src-tauri/src/dictation/store.rs). Without them no link controls it, and without the file of the script none runs.
