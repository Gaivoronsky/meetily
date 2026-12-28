# Recording window

While Meetily records, a small window over all programs shows that the recording runs and whether the microphone is heard. It also pauses, stops and discards the recording, so that Meetily itself can stay hidden. It never takes the keyboard focus from a call, and it appears over full-screen programs too. macOS only.

## Use

Choose the window in **Settings > Recording > Recording window**:

| Setting | Meaning |
| --- | --- |
| **Style** | **Classic**, a window with the wave of the sound and buttons below it. **Mini**, a pill that grows under the pointer. **None** |
| **Keep on screen** | The pill stays when nothing is recorded, and offers to start a recording |
| **Live text** | The last phrases instead of the wave. A click on the wave or the text switches between them |
| **Start and stop from any app** | A keyboard shortcut, Option+Shift+R at first |

Drag the window to another place; it is remembered. The arrows in the corner of the classic window and the context menu of the pill switch between the two styles.

The window also chooses the template of the next summaries. It is the same setting as **Template** in **Settings > Summary**, and it exists on every system. A template that you choose on the page of a meeting is only for that meeting. If the default template is deleted, new summaries use the standard one.

If the microphone stays silent for 10 seconds, the window says so.

### Discard a recording

The window also shows [dictations](DICTATION.md). A dictation during a meeting covers its controls until the text is written. The shortcut of the recording works meanwhile, and Esc discards the dictation from every program.

**Cancel** discards the recording: at once in the first 30 seconds, later after a question. **Esc** does the same, but only while the pointer is over the window. Everywhere else Esc belongs to the program that you use. During the transcription Esc only closes the window.

The folder with the transcript, and with the audio if it is saved, goes to the Trash. Meetily itself keeps nothing: there is no meeting, and nothing is offered for recovery.

### The shortcut

Click the field and press the keys: Command, Option or Control with another key, or a function key. Esc stops without a change. The place of the key counts and not its letter, so the shortcut works in every keyboard layout.

Pressed while the last recording is still being saved, it starts the next one as soon as that is done, and the window says so.

Superwhisper uses Option+Space. If both programs run, choose different keys.

## How it works

| Part | Location |
| --- | --- |
| The window, in SwiftUI, linked into the app | [recording-window/](../frontend/src-tauri/recording-window/), compiled by [build/recording_window.rs](../frontend/src-tauri/build/recording_window.rs) |
| What the window shows, its settings and the levels of the sound | [recording_window/](../frontend/src-tauri/src/recording_window/) |
| Discarding a recording | `cancel_recording` in [recording_commands.rs](../frontend/src-tauri/src/audio/recording_commands.rs) |
| Settings | [RecordingWindowSettings.tsx](../frontend/src/components/RecordingWindowSettings.tsx), [SummaryTemplateSettings.tsx](../frontend/src/components/SummaryTemplateSettings.tsx), [RecordingWindowContext.tsx](../frontend/src/contexts/RecordingWindowContext.tsx) |
| The form of a stored shortcut | [shortcut.ts](../frontend/src/lib/shortcut.ts) |
| How the saving goes, told to the window | [RecordingPhaseReporter.tsx](../frontend/src/components/RecordingPhaseReporter.tsx) |
| Forgetting a discarded recording | [RecordingStateContext.tsx](../frontend/src/contexts/RecordingStateContext.tsx), [TranscriptContext.tsx](../frontend/src/contexts/TranscriptContext.tsx) |

Rust follows a recording by the events that the interface uses too, and starts and stops it like the menu bar. The saving of a meeting happens in the interface, which reports it with `set_recording_window_phase`, as well as a start that it refuses without a model.

| Event for the interface | Meaning |
| --- | --- |
| `recording-window-settings-changed` | The window has changed its settings. Load them again |
| `recording-cancelled` | The recording was discarded. Comes after `recording-started`, and without `recording-stopped` |
| `recording-discarded` | Comes after `recording-cancelled`, when the files are put away. `trashed` is false if the folder could not be moved, and null without files |
| `open-settings` | The payload is a section, `"recording"` for the window. Without one the general settings open |
| `open-meetings` | Show the list of meetings |

While the settings wait for new keys, `pause_recording_shortcut` turns the current shortcut off.

A shortcut is stored as `alt+shift+KeyR`: modifiers in the order `cmd`, `ctrl`, `alt`, `shift`, then the `code` of a [KeyboardEvent](https://developer.mozilla.org/en-US/docs/Web/API/KeyboardEvent/code). A new key has to be added in `shortcut.ts` and in [HotKey.swift](../frontend/src-tauri/recording-window/HotKey.swift).
