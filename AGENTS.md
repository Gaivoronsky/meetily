# Agent Guide for Tandem

These instructions apply to AI coding agents working in this repository.

## Project Overview

- Tandem is a desktop application for recording meetings, transcribing audio, and generating summaries. It is a fork of [Meetily](https://github.com/Zackriya-Solutions/meetily), and was called so.
- The supported app lives in `frontend/`: Next.js/React provides the UI, and the Rust/Tauri core handles native behavior, audio, persistence, transcription, and summary orchestration.
- Local transcription uses Whisper, Parakeet, TinyASR or Cohere Transcribe. Summaries use the configured local or cloud provider; do not assume every provider runs locally.
- Frontend code invokes Tauri commands; Rust emits events that update frontend state. Preserve existing command contracts, event payloads, and state ownership.
- `backend/` is an unsupported legacy archive, not a runtime dependency or a place to add new application behavior. Its FastAPI/CORS behavior is not a supported production API.

See [architecture and audio pipeline](docs/architecture.md), including [frontend/native communication](docs/architecture.md#frontend-and-native-communication) and [model management](docs/architecture.md#transcription-and-model-management).

## Development Commands

Use pnpm 9.15.9. Run these commands from `frontend/`:

Before running desktop dev/build commands, complete the [first-run sidecar setup](docs/BUILDING.md#first-run-sidecar-setup). Installing frontend dependencies alone does not stage `llama-helper`.

| Command | Purpose |
| --- | --- |
| `pnpm install --frozen-lockfile` | Install the committed dependency set |
| `pnpm run tauri:dev` | Run the full desktop app |
| `pnpm run tauri:build` | Build the desktop app for production |

Use the Tauri app for development and validation; a standalone Next.js server does not exercise native commands, audio, or permissions.

See [build and platform setup](docs/BUILDING.md), [development commands and debugging](docs/BUILDING.md#development-commands-and-debugging), and [GPU acceleration](docs/GPU_ACCELERATION.md) for prerequisites and platform-specific options. After sidecar preparation, prefer the package scripts over clean-run wrappers, which can remove dependencies and generated output.

## Working in This Repository

- Read the relevant source before editing and follow existing patterns. Keep changes focused on the requested problem.
- Implement native behavior through existing Rust services and Tauri commands/events. Check callers and listeners when changing an interface.
- Check source and configuration before repeating technical examples or assumptions from documentation.

## Engineering Guardrails

- Preserve both audio outputs: recordings receive mixed audio (and the two sounds apart for a second track), while transcription receives VAD-selected speech. A change to one path must not silently break the other.
- Preserve sample-rate conversions and the channel-drain/flush behavior during recording shutdown. Read the current pipeline and VAD implementation rather than assuming timing constants.
- Follow existing shared-state synchronization and async boundaries. Do not block async tasks or audio callbacks with expensive work.
- Use `perf_debug!()` and `perf_trace!()` for hot-path logging that should disappear in release builds. Keep pipeline and worker diagnostics aggregated rather than adding per-chunk logs.
- Reuse `AudioBufferPool` where applicable instead of adding avoidable audio-buffer allocations.
- Use Tauri path APIs for application files; do not hardcode platform-specific paths. Preserve platform permission handling.
- Texts say Tandem. In small letters `meetily` is a name that installed apps depend on (identifiers, files, keys, the program): keep it, see [Names from Before](docs/architecture.md#names-from-before).
- Use "microphone" and "system" consistently for audio-device roles. Keep errors user-friendly and logs diagnostic without exposing private meeting content.

## Source Map

| Area | Start here |
| --- | --- |
| Tauri entry point and command registration | [lib.rs](frontend/src-tauri/src/lib.rs) |
| Meeting persistence | [database/](frontend/src-tauri/src/database/) |
| Recording commands and lifecycle | [recording_commands.rs](frontend/src-tauri/src/audio/recording_commands.rs), [recording_manager.rs](frontend/src-tauri/src/audio/recording_manager.rs) |
| Device discovery and platform configuration | [devices/](frontend/src-tauri/src/audio/devices/) |
| Audio permissions | [permissions.rs](frontend/src-tauri/src/audio/permissions.rs) |
| Audio capture | [capture/](frontend/src-tauri/src/audio/capture/) |
| Mixing, resampling, VAD, and what a model gets of a meeting | [pipeline.rs](frontend/src-tauri/src/audio/pipeline.rs), [vad.rs](frontend/src-tauri/src/audio/vad.rs), [phrases.rs](frontend/src-tauri/src/audio/phrases.rs), [architecture.md](docs/architecture.md#phrases) |
| Recording output | [recording_saver.rs](frontend/src-tauri/src/audio/recording_saver.rs) |
| Transcription providers and workers | [transcription/](frontend/src-tauri/src/audio/transcription/) |
| Whisper model loading and acceleration | [whisper_engine/](frontend/src-tauri/src/whisper_engine/) |
| Parakeet model loading and inference | [parakeet_engine/](frontend/src-tauri/src/parakeet_engine/) |
| TinyASR models, languages, and inference (GPL dependency) | [tinyasr_engine/](frontend/src-tauri/src/tinyasr_engine/), [TINYASR.md](docs/TINYASR.md) |
| Cohere Transcribe models, spectrogram, and inference | [cohere_engine/](frontend/src-tauri/src/cohere_engine/), [COHERE.md](docs/COHERE.md) |
| Speakers and both sides of saved meetings, "You" and "Others" in live ones | [diarization/](frontend/src-tauri/src/diarization/), [sources.rs](frontend/src-tauri/src/audio/sources.rs), [SPEAKERS.md](docs/SPEAKERS.md) |
| Checks of downloaded Whisper and built-in language models | [model_files.rs](frontend/src-tauri/src/model_files.rs) |
| Folder with all data, which can be moved (macOS) | [data_place/](frontend/src-tauri/src/data_place/), [MEETINGS.md](docs/MEETINGS.md#folder-with-all-data), [architecture.md](docs/architecture.md#folder-of-the-data) |
| Damaged settings files | [settings_files.rs](frontend/src-tauri/src/settings_files.rs), [architecture.md](docs/architecture.md#settings-files) |
| Quitting during a recording | [quit.rs](frontend/src-tauri/src/quit.rs), [MEETINGS.md](docs/MEETINGS.md#quit-during-a-recording) |
| Continuing, sharing, notes and earlier summaries of finished meetings | [join.rs](frontend/src-tauri/src/audio/join.rs), [export.rs](frontend/src-tauri/src/export.rs), [text_import.rs](frontend/src-tauri/src/text_import.rs), [MEETINGS.md](docs/MEETINGS.md) |
| Offers to record calls (macOS) | [call_detection/](frontend/src-tauri/src/call_detection/), [CALLS.md](docs/CALLS.md) |
| Program in which the call of a meeting was held (macOS) | [meeting_program.rs](frontend/src-tauri/src/meeting_program.rs), [MEETINGS.md](docs/MEETINGS.md#program-of-a-call) |
| Window that shows and controls a recording (macOS) | [recording_window/](frontend/src-tauri/src/recording_window/), [recording-window/](frontend/src-tauri/recording-window/) in Swift, [RECORDING_WINDOW.md](docs/RECORDING_WINDOW.md) |
| Dictation into other programs (macOS) | [dictation/](frontend/src-tauri/src/dictation/), [DICTATION.md](docs/DICTATION.md) |
| Command, hooks and opening at login after the app was moved or renamed (macOS) | [moved.rs](frontend/src-tauri/src/moved.rs), [architecture.md](docs/architecture.md#names-from-before) |
| Command line (macOS) | [cli.rs](frontend/src-tauri/src/cli.rs), [DICTATION.md](docs/DICTATION.md#command-line), commands for Raycast in [launchers/](scripts/launchers/) |
| Meetings from the calendar (macOS) | [calendar/](frontend/src-tauri/src/calendar/), [meeting_events.rs](frontend/src-tauri/src/meeting_events.rs), [CALLS.md](docs/CALLS.md#calendar) |
| Answers to coding agents by voice (macOS) | [agents/](frontend/src-tauri/src/agents/), [AGENTS_BY_VOICE.md](docs/AGENTS_BY_VOICE.md) |
| Meetings, dictations and vocabulary for Claude (MCP server) | [claude/](frontend/src-tauri/src/claude/), [CLAUDE_CONNECTION.md](docs/CLAUDE_CONNECTION.md) |
| API keys, on macOS in the login keychain | [api_keys/](frontend/src-tauri/src/api_keys/), [DICTATION.md](docs/DICTATION.md#api-keys) |
| Summary providers and orchestration | [summary/](frontend/src-tauri/src/summary/) |
| Templates of summaries | [templates/](frontend/src-tauri/src/summary/templates/), [MEETINGS.md](docs/MEETINGS.md#templates-of-summaries) |
| Summaries by the user's Claude Code | [claude_code.rs](frontend/src-tauri/src/summary/claude_code.rs), [CLAUDE_SUMMARIES.md](docs/CLAUDE_SUMMARIES.md) |
| A meeting for a chat in the Claude app (macOS) | [discuss.rs](frontend/src-tauri/src/claude/discuss.rs), [discussInClaude.ts](frontend/src/lib/discussInClaude.ts), [CLAUDE_SUMMARIES.md](docs/CLAUDE_SUMMARIES.md#discuss-a-meeting-in-the-claude-app) |
| Look of the interface | [DESIGN.md](docs/DESIGN.md) |
| Logo and icons | [Mark.tsx](frontend/src/components/Mark.tsx), [make-icons.swift](scripts/logo/make-icons.swift), [DESIGN.md](docs/DESIGN.md#logo) |
| Sections of the settings | [sections.ts](frontend/src/components/Settings/sections.ts), [SettingsDialog.tsx](frontend/src/components/Settings/SettingsDialog.tsx), [DESIGN.md](docs/DESIGN.md#settings) |
| Help page: the documents of docs/ without their parts about the code, and the privacy policy. A heading of the second level that is only about the code needs one of the names there | [help.rs](frontend/src-tauri/src/help.rs), [help.ts](frontend/src/lib/help.ts) |
| Recording UI and shared frontend state | [page.tsx](frontend/src/app/page.tsx), [SidebarProvider.tsx](frontend/src/components/Sidebar/SidebarProvider.tsx), [RecordingStateContext.tsx](frontend/src/contexts/RecordingStateContext.tsx) |

## Verification and Privacy

- Exercise the changed path in the Tauri app when application behavior changes. Check relevant platform permissions, devices, and models for native/audio work.
- Use existing frontend tests under `frontend/tests/` and Rust tests for the affected subsystem. Inspect their runner and configuration before choosing commands; do not assume a `pnpm test` script exists.
- For documentation-only changes, check links and any changed commands or configuration rather than building the app unnecessarily.
- Report exactly what ran, observed results, the platform, and what remains untested. Never invent build, test, or hardware results.
- Use synthetic or redacted reproduction data. Never share private recordings, transcripts, credentials, or unredacted logs and attachments.

## Issues, PRs, and Authorization

- When preparing an issue or PR, read and follow [CONTRIBUTING.md](CONTRIBUTING.md) for duplicate searches, coordination with existing work, branch targets, review expectations, and submission requirements. Local-only edits and investigations do not require a GitHub duplicate search.
- Do not commit, push, create issues or PRs, or post comments without explicit user authorization for that action. Permission to edit locally is not permission to publish.
- Before requesting publication authorization, provide related issue/PR links, a concise change explanation, verification results, and known limitations.
