# Recording window

While Tandem records, a small window over all programs shows that the recording runs and whether the microphone is heard. It also pauses, stops and discards the recording, so that Tandem itself can stay hidden. It never takes the keyboard focus from a call, and it appears over full-screen programs too. While Tandem itself is in front and shows the recording, it [makes room](#while-tandem-is-in-front). macOS only.

## Use

Choose the window in **Settings > Appearance > Recording window**:

| Setting | Meaning |
| --- | --- |
| **Style** | **Classic**, a window with the wave of the sound and buttons below it. **Mini**, a pill that grows under the pointer. **None**, see [below](#without-a-window) |
| **Keep on screen** | While nothing is recorded, a thin line stays in the place of the pill. Near the pointer it opens and has three buttons: the mode of [dictation](DICTATION.md), a recording, and the large window. A button says what it does, and its keys, when the pointer rests on it |
| **Live text** | The last phrases instead of the wave. A click on the wave or the text switches between them. A mode of dictation can have [its own choice](DICTATION.md#modes). After a dictation also what [Claude writes](DICTATION.md#what-happens). In a mode with a voice model of Deepgram or ElevenLabs the company gets the sound [while you speak](DICTATION.md#while-you-still-speak) then |
| **Start and stop from any app** | A keyboard shortcut in **Settings > Shortcuts**, Option+Shift+R at first |

Drag the window to another place; it is remembered. A window that is dropped over the edge of the screen comes back. The arrows in the corner of the classic window and the context menu of the pill switch between the two styles. So does **Command+M** while the pointer is over the classic window; everywhere else these keys belong to the program in front. The menu also opens the settings, the dictations and the meetings.

The large window without a recording offers both: **Dictate** and **Record a meeting**, each with its keys. Below them are the mode of the next dictation and the template of the next summary, and a click on one opens its list. What you start there stays in the large window, but only this time: the style of the settings does not change.

If you minimize the main window during a meeting, with Command+M, its yellow button or **Minimize** at the top of the recording, the large recording window becomes a pill. This is only for this meeting too. **Expand Window** in the menu of the pill brings the large one back.

An open list, and the large window while nothing is recorded, close with a click somewhere else. A window that records or shows a text stays.

If there is no voice model, the window says so while you dictate, and a button downloads the usual one, with its size on it. If the settings want another kind of model, the button opens them. The pill has this in its menu.

The window also chooses the template of the next summaries. It is the same setting as **Template** in **Settings > Summary**, and it exists on every system. A template that you choose on the page of a meeting is only for that meeting. If the default template is deleted, new summaries use the standard one. [Own templates](MEETINGS.md#templates-of-summaries) are in the list as soon as they are saved.

If the microphone stays silent for 10 seconds, the window says so, for a [dictation](DICTATION.md#microphones) with the microphone of a closed Mac at once, and also if the sound cannot be [saved as usual](MEETINGS.md#folder-of-the-recordings). The wave leaves out the noise of the room: what is not much louder than the quietest moment of the last 3 seconds is drawn as silence. Only the picture changes, not the recording.

### While Tandem is in front

Tandem itself shows a recording [in its whole window](MEETINGS.md#while-something-is-recorded), with the same buttons. So the recording window of a meeting goes while Tandem is in front and shows the recording, or the [light](MEETINGS.md#after-the-stop) after it. It comes back to its place, as large as it was, when you go to another program, open another page or the settings, or hide Tandem. If you minimize Tandem, it comes back as a pill, see [above](#use).

Some things it still shows then:

- a [dictation](DICTATION.md), because nothing else shows that
- why a recording did not start or could not be saved, or that its sound has ended
- a list that you have opened in it, or its question before a recording is discarded, until you have answered
- the line of **Keep on screen**, while nothing is recorded

### Without a window

With the style **None** nothing appears while you record or dictate. What a dictation has to tell afterwards, for example that the text was only copied, comes as a notification of macOS. A click on it opens the dictations, or the models if there is none. The notification never has the dictated text in it.

- macOS asks whether Tandem may send notifications when you choose **None**, or with the first notice. The answer also counts for the [notifications about recordings](MEETINGS.md#notifications), which have a switch of their own.
- If you do not allow them, or have switched their banners off, the large window tells the notices as with the other styles, so that you do not miss a text. Tandem cannot see whether a Focus of macOS holds a notification back. So a sound also tells that a text did not get to the cursor, if the sound effects are on.
- The list of modes and the question before a long dictation is discarded still open the window, because they need an answer.
- **Settings > Other > Keep the window open** has no effect.
- During a meeting only Tandem itself says that the microphone is silent, below your [notes](MEETINGS.md#while-something-is-recorded).

### Discard a recording

The window also shows [dictations](DICTATION.md). A dictation during a meeting covers its controls until the text is written. The shortcut of the recording works meanwhile, and Esc discards the dictation from every program.

**Cancel** discards the recording: at once in the first 30 seconds, later after a question. **Esc** does the same, but only while the pointer is over the window. Everywhere else Esc belongs to the program that you use. During the transcription Esc only closes the window.

The button with the bin at the top of the recording in Tandem itself does the same.

The folder with the transcript, and with the audio if it is saved, goes to the Trash. Tandem itself keeps nothing: there is no meeting, and nothing is offered for recovery.

### The shortcut

Click the field and press the keys: Command, Option or Control with another key, or a function key. Esc stops without a change. The place of the key counts and not its letter, so the shortcut works in every keyboard layout.

Pressed while the last recording is still being saved, it starts the next one as soon as that is done, and the window says so.

Superwhisper uses Option+Space. If both programs run, choose different keys. If dictation or something else in Tandem has the keys of the recording, Tandem [asks which one keeps them](DICTATION.md#the-same-keys-twice).

## How it works

| Part | Location |
| --- | --- |
| The window, in SwiftUI, linked into the app | [recording-window/](../frontend/src-tauri/recording-window/), compiled by [build/recording_window.rs](../frontend/src-tauri/build/recording_window.rs) |
| Notifications instead of the window, and those [about recordings](MEETINGS.md#notifications) | [Notices.swift](../frontend/src-tauri/recording-window/Notices.swift) |
| What the window shows, its settings and the levels of the sound | [recording_window/](../frontend/src-tauri/src/recording_window/) |
| Discarding a recording | `cancel_recording` in [recording_commands.rs](../frontend/src-tauri/src/audio/recording_commands.rs) |
| Settings | [RecordingWindowSettings.tsx](../frontend/src/components/RecordingWindowSettings.tsx), [SummaryTemplateSettings.tsx](../frontend/src/components/SummaryTemplateSettings.tsx), [RecordingWindowContext.tsx](../frontend/src/contexts/RecordingWindowContext.tsx) |
| The form of a stored shortcut | [shortcut.ts](../frontend/src/lib/shortcut.ts) |
| When it makes room for the main window | [RecordingInFront.tsx](../frontend/src/components/RecordingInFront.tsx), `makes_room` in [controller.rs](../frontend/src-tauri/src/recording_window/controller.rs) |
| How the saving goes, told to the window | [RecordingPhaseReporter.tsx](../frontend/src/components/RecordingPhaseReporter.tsx) |
| Forgetting a discarded recording | [RecordingStateContext.tsx](../frontend/src/contexts/RecordingStateContext.tsx), [TranscriptContext.tsx](../frontend/src/contexts/TranscriptContext.tsx) |

Rust follows a recording by the events that the interface uses too, and starts and stops it like the menu bar. The saving of a meeting happens in the interface, which reports it with `set_recording_window_phase`, as well as a start that it refuses without a model.

With `set_recording_in_front` the interface says that the main window is in front and shows Home or the veil after a recording, and also when that is over. A change of the focus counts after 200 ms, so that nothing flickers. Rust decides whether the window makes room, see `can_make_room` in [state.rs](../frontend/src-tauri/src/recording_window/state.rs), and tells it with `makesRoom`. The style `None` is not used for that: the window would ask for the permission to send notifications. When the page is loaded again or the main window is destroyed, [lib.rs](../frontend/src-tauri/src/lib.rs) takes the word back.

| Event for the interface | Meaning |
| --- | --- |
| `recording-window-settings-changed` | The window has changed its settings. Load them again |
| `recording-cancelled` | The recording was discarded. Comes after `recording-started`, and without `recording-stopped` |
| `recording-discarded` | Comes after `recording-cancelled`, when the files are put away. `trashed` is false if the folder could not be moved, and null without files |
| `recording-microphone-silent` | Whether the microphone of the meeting has sent nothing for 10 seconds. Comes with every change, also with the style **None**. A page that has just opened asks with `is_recording_microphone_silent` |
| `recording-levels` | How loud both sides are, only for a page that wants it, see [architecture.md](architecture.md#levels-of-the-voices) |
| `recording-storage-problem` | Why the sound is not saved as usual, or null when that is over |
| `open-settings` | The payload is a section of [sections.ts](../frontend/src/components/Settings/sections.ts): `"appearance"` for the window, `"shortcuts"` while it shows a dictation, or `"transcription"` if there is no model for it. Without one the first section opens |
| `open-meetings`, `open-dictations` | Show the list of meetings or dictations |
| `open-help` | Show the help page, for the menus. The payload `"report"` goes to its part for reports |

While the settings wait for new keys, `pause_recording_shortcut` turns the current shortcut off.

A shortcut is stored as `alt+shift+KeyR`: modifiers in the order `cmd`, `ctrl`, `alt`, `shift`, then the `code` of a [KeyboardEvent](https://developer.mozilla.org/en-US/docs/Web/API/KeyboardEvent/code). A new key has to be added in `shortcut.ts` and in [HotKey.swift](../frontend/src-tauri/recording-window/HotKey.swift).
