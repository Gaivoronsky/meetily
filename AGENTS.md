# Agent Guide for Tandem

These instructions apply to AI coding agents working in this repository.

## Project Overview

- Tandem is a desktop application for recording meetings, transcribing audio, and generating summaries. It grew out of [Meetily](https://github.com/Zackriya-Solutions/meetily), and was called so.
- The supported app lives in `frontend/`: Next.js/React provides the UI, and the Rust/Tauri core handles native behavior, audio, persistence, transcription, and summary orchestration.
- Local transcription uses Whisper, Parakeet, TinyASR or Cohere Transcribe. Summaries use the configured local or cloud provider; do not assume every provider runs locally.
- Frontend code invokes Tauri commands; Rust emits events that update frontend state. Preserve existing command contracts, event payloads, and state ownership.

See [architecture and audio pipeline](docs/architecture.md), including [frontend/native communication](docs/architecture.md#frontend-and-native-communication) and [model management](docs/architecture.md#transcription-and-model-management).

## Development Commands

Use pnpm 9.15.9 and Rust 1.99.1: with 1.100 and later the build fails, see [What you need](docs/BUILDING.md#what-you-need). Before running desktop dev/build commands or Rust tests, put the [helper for the built-in model](docs/BUILDING.md#the-helper-for-the-built-in-model) into its place. Installing frontend dependencies alone does not stage `llama-helper`; `./dev-gpu.sh` and `./build-gpu.sh` build it and then run the commands for the app.

Run these commands from `frontend/`:

| Command | Purpose |
| --- | --- |
| `pnpm install --frozen-lockfile` | Install the committed dependency set |
| `pnpm run tauri:dev` | Run the full desktop app |
| `pnpm run tauri:build` | Build the desktop app for production |
| `pnpm exec tsc --noEmit` | Check the types |
| `bun test tests` | Run the interface tests, which also check the documents |
| `cargo test --lib`, from `frontend/src-tauri/` | Run the Rust tests |

Use the Tauri app for development and validation; a standalone Next.js server does not exercise native commands, audio, or permissions.

See [building](docs/BUILDING.md), [its commands](docs/BUILDING.md#commands), [logs and debugging](docs/BUILDING.md#logs-and-debugging), and [graphics cards](docs/GPU_ACCELERATION.md) for prerequisites and platform-specific options. Do not use the clean-run wrappers: they delete dependencies and generated output first.

## Working in This Repository

- Read the relevant source before editing and follow existing patterns. Keep changes focused on the requested problem.
- Implement native behavior through existing Rust services and Tauri commands/events. Check callers and listeners when changing an interface.
- Check source and configuration before repeating technical examples or assumptions from documentation. When you change what a document describes, change the document too.

## Engineering Guardrails

- Preserve both audio outputs: recordings receive mixed audio (and the two sounds apart for a second track), while transcription receives VAD-selected speech. A change to one path must not silently break the other.
- Preserve sample-rate conversions and the channel-drain/flush behavior during recording shutdown. Read the current pipeline and VAD implementation rather than assuming timing constants.
- Follow existing shared-state synchronization and async boundaries. Do not block async tasks or audio callbacks with expensive work.
- Use `perf_debug!()` and `perf_trace!()` for hot-path logging that should disappear in release builds. Keep pipeline and worker diagnostics aggregated rather than adding per-chunk logs.
- Reuse `AudioBufferPool` where applicable instead of adding avoidable audio-buffer allocations.
- Work that takes long and must not be interrupted holds an `Awake` with a reason that people understand, see [awake.rs](frontend/src-tauri/src/audio/awake.rs): an update waits for it and shows it. For what only the page knows there is [useUnfinished](frontend/src/hooks/useUnfinished.ts).
- Use Tauri path APIs for application files; do not hardcode platform-specific paths. Preserve platform permission handling.
- Texts say Tandem. In small letters `meetily` is a name that installed apps depend on (files, keys, the program): keep it, see [Names from Before](docs/architecture.md#names-from-before).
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
| The microphone and the sound of the computer during a pause (macOS) | [pause.rs](frontend/src-tauri/src/audio/pause.rs), [architecture.md](docs/architecture.md#a-pause) |
| Mixing, resampling, VAD, and what a model gets of a meeting | [pipeline.rs](frontend/src-tauri/src/audio/pipeline.rs), [vad.rs](frontend/src-tauri/src/audio/vad.rs), [phrases.rs](frontend/src-tauri/src/audio/phrases.rs), [architecture.md](docs/architecture.md#phrases) |
| Recording output, and its parts, which are the only sound until `audio.mp4` is whole | [recording_saver.rs](frontend/src-tauri/src/audio/recording_saver.rs), [checkpoints.rs](frontend/src-tauri/src/audio/checkpoints.rs), [architecture.md](docs/architecture.md#parts-of-a-recording) |
| Transcription providers and workers | [transcription/](frontend/src-tauri/src/audio/transcription/) |
| How hard the Mac works for a model: calm if nobody waits (macOS), and the threads of ONNX Runtime and TinyASR | [effort/](frontend/src-tauri/src/effort/), [architecture.md](docs/architecture.md#effort-of-the-models) |
| Whisper model loading and acceleration | [whisper_engine/](frontend/src-tauri/src/whisper_engine/) |
| Parakeet model loading and inference | [parakeet_engine/](frontend/src-tauri/src/parakeet_engine/) |
| TinyASR models, languages, and inference (GPL dependency) | [tinyasr_engine/](frontend/src-tauri/src/tinyasr_engine/), [TINYASR.md](docs/TINYASR.md) |
| Cohere Transcribe models, spectrogram, and inference | [cohere_engine/](frontend/src-tauri/src/cohere_engine/), [COHERE.md](docs/COHERE.md) |
| Speakers and both sides of saved meetings, "You" and "Others" in live ones | [diarization/](frontend/src-tauri/src/diarization/), [sources.rs](frontend/src-tauri/src/audio/sources.rs), [SPEAKERS.md](docs/SPEAKERS.md) |
| People: who a named speaker is, their list and pages, renaming, putting together and deleting | [person.rs](frontend/src-tauri/src/database/repositories/person.rs), [people.rs](frontend/src-tauri/src/people.rs), [app/people/](frontend/src/app/people/), [components/People/](frontend/src/components/People/), [SPEAKERS.md](docs/SPEAKERS.md#people), [architecture.md](docs/architecture.md#people) |
| Voices of people: samples, who is recognized, erasing. Nothing of a voice may leave the computer or get into a log, and [promise.rs](frontend/src-tauri/src/voices/promise.rs) helps to test that | [voices/](frontend/src-tauri/src/voices/), [voice.rs](frontend/src-tauri/src/database/repositories/voice.rs), [voices.ts](frontend/src/lib/voices.ts), [SPEAKERS.md](docs/SPEAKERS.md#voices), [architecture.md](docs/architecture.md#voices), [PRIVACY_POLICY.md](PRIVACY_POLICY.md#voices-of-people) |
| Notes of a meeting: their editor, and the text that is saved. Whatever reads or changes that text has to keep its lines and their times | [components/Notes/](frontend/src/components/Notes/), [notesText.ts](frontend/src/lib/notesText.ts), [meeting_notes.rs](frontend/src-tauri/src/meeting_notes.rs), [MEETINGS.md](docs/MEETINGS.md#your-notes), [DESIGN.md](docs/DESIGN.md#notes) |
| Tasks from meetings: what is saved and who somebody in a task is now, the search by a model after a summary, Reminders (macOS). Whatever gives the speakers of a meeting other keys has to tell [task.rs](frontend/src-tauri/src/database/repositories/task.rs) | [tasks/](frontend/src-tauri/src/tasks/), [tasks.ts](frontend/src/lib/tasks.ts), [Reminders.swift](frontend/src-tauri/recording-window/Reminders.swift), [TASKS.md](docs/TASKS.md), [architecture.md](docs/architecture.md#tasks) |
| Checks of downloaded Whisper and built-in language models | [model_files.rs](frontend/src-tauri/src/model_files.rs) |
| Folder with all data, which can be moved (macOS) | [data_place/](frontend/src-tauri/src/data_place/), [MEETINGS.md](docs/MEETINGS.md#folder-with-all-data), [architecture.md](docs/architecture.md#folder-of-the-data) |
| Damaged settings files | [settings_files.rs](frontend/src-tauri/src/settings_files.rs), [architecture.md](docs/architecture.md#settings-files) |
| Notifications of the system about a recording. The name of a meeting must not get into the log | [notifications/](frontend/src-tauri/src/notifications/), on macOS with [Notices.swift](frontend/src-tauri/recording-window/Notices.swift), which also has those of dictations, [MEETINGS.md](docs/MEETINGS.md#notifications) |
| Quitting during a recording | [quit.rs](frontend/src-tauri/src/quit.rs), [MEETINGS.md](docs/MEETINGS.md#quit-during-a-recording) |
| Continuing, sharing, notes and earlier summaries of finished meetings | [join.rs](frontend/src-tauri/src/audio/join.rs), [export.rs](frontend/src-tauri/src/export.rs), [text_import.rs](frontend/src-tauri/src/text_import.rs), [MEETINGS.md](docs/MEETINGS.md) |
| Offers to record calls (macOS) | [call_detection/](frontend/src-tauri/src/call_detection/), [CALLS.md](docs/CALLS.md) |
| Program in which the call of a meeting was held (macOS) | [meeting_program.rs](frontend/src-tauri/src/meeting_program.rs), [MEETINGS.md](docs/MEETINGS.md#program-of-a-call) |
| Window that shows and controls a recording (macOS) | [recording_window/](frontend/src-tauri/src/recording_window/), [recording-window/](frontend/src-tauri/recording-window/) in Swift, [RECORDING_WINDOW.md](docs/RECORDING_WINDOW.md) |
| What the main window shows while a meeting is recorded and processed: the light, the veil, and how loud both sides are | [MeetingStageContext.tsx](frontend/src/contexts/MeetingStageContext.tsx), [meetingStage.ts](frontend/src/lib/meetingStage.ts), [MeetingLight/](frontend/src/components/MeetingLight/), [levels.rs](frontend/src-tauri/src/recording_window/levels.rs), [architecture.md](docs/architecture.md#the-light-over-a-meeting), [DESIGN.md](docs/DESIGN.md#light) |
| Dictation into other programs (macOS) | [dictation/](frontend/src-tauri/src/dictation/), [DICTATION.md](docs/DICTATION.md) |
| Command, hooks and opening at login after the app was moved or renamed, or with a second app (macOS) | [moved.rs](frontend/src-tauri/src/moved.rs), [architecture.md](docs/architecture.md#two-apps-on-one-mac) |
| New versions of a downloaded app: the daily look, the copy of the database, the replacement (macOS) | [updates/](frontend/src-tauri/src/updates/), [components/Updates/](frontend/src/components/Updates/), [useUpdates.ts](frontend/src/hooks/useUpdates.ts), [update-files.sh](scripts/update-files.sh), [UPDATES.md](docs/UPDATES.md), [architecture.md](docs/architecture.md#updates), [BUILDING.md](docs/BUILDING.md#updates) |
| Command line (macOS) | [cli.rs](frontend/src-tauri/src/cli.rs), [DICTATION.md](docs/DICTATION.md#command-line), commands for Raycast in [launchers/](scripts/launchers/) |
| Meetings from the calendar (macOS) | [calendar/](frontend/src-tauri/src/calendar/), [meeting_events.rs](frontend/src-tauri/src/meeting_events.rs), [CALLS.md](docs/CALLS.md#calendar) |
| Answers to coding agents by voice (macOS) | [agents/](frontend/src-tauri/src/agents/), [AGENTS_BY_VOICE.md](docs/AGENTS_BY_VOICE.md) |
| Meetings, tasks, dictations and vocabulary for Claude (MCP server) | [claude/](frontend/src-tauri/src/claude/), [CLAUDE_CONNECTION.md](docs/CLAUDE_CONNECTION.md) |
| API keys, on macOS in the login keychain | [api_keys/](frontend/src-tauri/src/api_keys/), [DICTATION.md](docs/DICTATION.md#api-keys) |
| Summary providers and orchestration | [summary/](frontend/src-tauri/src/summary/) |
| Templates of summaries | [templates/](frontend/src-tauri/src/summary/templates/), [MEETINGS.md](docs/MEETINGS.md#templates-of-summaries) |
| Summaries by the user's Claude Code | [claude_code.rs](frontend/src-tauri/src/summary/claude_code.rs), [CLAUDE_SUMMARIES.md](docs/CLAUDE_SUMMARIES.md) |
| A meeting for a chat in the Claude app (macOS) | [discuss.rs](frontend/src-tauri/src/claude/discuss.rs), [discussInClaude.ts](frontend/src/lib/discussInClaude.ts), [CLAUDE_SUMMARIES.md](docs/CLAUDE_SUMMARIES.md#discuss-a-meeting-in-the-claude-app) |
| Look of the interface | [DESIGN.md](docs/DESIGN.md) |
| Logo and icons | [Mark.tsx](frontend/src/components/Mark.tsx), [make-icons.swift](scripts/logo/make-icons.swift), [DESIGN.md](docs/DESIGN.md#logo) |
| Sections of the settings | [sections.ts](frontend/src/components/Settings/sections.ts), [SettingsDialog.tsx](frontend/src/components/Settings/SettingsDialog.tsx), [DESIGN.md](docs/DESIGN.md#settings) |
| Help page: the documents of docs/ without their parts about the code, and the privacy policy. A heading of the second level that is only about the code needs one of the names there | [help.rs](frontend/src-tauri/src/help.rs), [help.ts](frontend/src/lib/help.ts) |
| Recording UI and shared frontend state | [page.tsx](frontend/src/app/page.tsx), [_components/](frontend/src/app/_components/), [RecordingControls.tsx](frontend/src/components/RecordingControls.tsx), [SidebarProvider.tsx](frontend/src/components/Sidebar/SidebarProvider.tsx), [RecordingStateContext.tsx](frontend/src/contexts/RecordingStateContext.tsx) |

## Verification and Privacy

- Exercise the changed path in the Tauri app when application behavior changes. Check relevant platform permissions, devices, and models for native/audio work.
- Use the existing frontend tests under `frontend/tests/`, which run with Bun, and the Rust tests of the affected subsystem. There is no `pnpm test` script. The Rust test `test_builtin_mic_detection` has always failed.
- For documentation-only changes, run `bun test tests`: it checks links and anchors, every place in the settings that a document names, and the name of the app. Check changed commands against the scripts rather than building the app unnecessarily.
- Report exactly what ran, observed results, the platform, and what remains untested. Never invent build, test, or hardware results.
- Use synthetic or redacted reproduction data. Never share private recordings, transcripts, credentials, or unredacted logs and attachments.

## Issues, PRs, and Authorization

- When preparing an issue or PR, read and follow [CONTRIBUTING.md](CONTRIBUTING.md) for duplicate searches, coordination with existing work, branch targets, review expectations, and submission requirements. Local-only edits and investigations do not require a GitHub duplicate search.
- Do not commit, push, create issues or PRs, or post comments without explicit user authorization for that action. Permission to edit locally is not permission to publish.
- Before requesting publication authorization, provide related issue/PR links, a concise change explanation, verification results, and known limitations.
