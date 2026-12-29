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

## Settings Files

Most settings are small JSON files in the data folder. Those that Rust writes itself go to a temporary file first, so a crash leaves the old one whole. `tauri-plugin-store` writes its files directly.

A damaged file gets another name beside the new one, such as `calendar.json.damaged`, the defaults are used, and Meetily says once which settings that are and where the old file is. With the defaults Claude may read nothing, the calendar is not read, and no call is recorded by itself. The audio of recordings is saved again, also if that was switched off. If the disk does not give a file of Rust at the moment, it is left alone, and nothing is saved over it. The files of the plugin are looked at before it reads them, because it begins empty and writes over a damaged file. If the disk does not give one of these at the moment, the plugin still writes over it. See [settings_files.rs](../frontend/src-tauri/src/settings_files.rs).

The recording window allows nothing and has a style and a place that people get used to. So its last readable settings are kept as `recording-window.json.last`, and come back instead of the defaults if the file is damaged. The last change can be missing then, and Meetily says so.

The settings, modes and vocabulary of dictation are not replaced by defaults. Nothing is saved over a damaged one, and the page of the dictations says so until it is repaired, see [store.rs](../frontend/src-tauri/src/dictation/store.rs). Without them no link controls it, and without the file of the script none runs.
