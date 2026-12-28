# Dictation

macOS only. Press Option+Space in any program, speak, press it again: the text appears where the cursor is. Holding the keys works too: the dictation ends with the release. Esc discards it, after 30 seconds with a question.

## What happens

1. The microphone of the recording settings is opened. The sound stays in memory, and the [recording window](RECORDING_WINDOW.md) shows its wave. A soft sound is played, and music and videos are paused.
2. After the stop the sound is saved, made as loud as in a meeting and transcribed on this Mac with the model of the transcription settings.
3. Replacements of the vocabulary are applied, and once more to what Claude writes.
4. If the mode asks for it, Claude Code rewrites the text. If that fails or takes more than a minute, the transcribed text is used.
5. The text is saved in the history, then pasted into the field that has the cursor now. The clipboard gets its old content back after a second. The key for sending, or Shift held at this moment, also presses Return.

A dictation during a meeting works. The microphone of the meeting is silent meanwhile, and other sound is not changed.

Without the Accessibility permission, or when the cursor is in no text field, the text stays on the clipboard and the window says so. Some programs tell nothing about their fields: there the text is pasted and also stays on the clipboard.

A click on the wave shows the words while you speak. For that the last 20 seconds are transcribed again and again, which costs battery.

## Modes

| Preset | Text goes to Claude | Context |
| --- | --- | --- |
| Voice to text | no | none |
| Message, Mail, Note | yes | none |
| Super | yes | program and page address, selected text, copied text |
| Custom | yes, with own instructions | what is switched on |

"Claude" stands here for the language model of the mode: a model of Claude Code, or the one that writes the summaries, which can run on this computer.

A mode can belong to programs and sites. A site wins over its browser, a longer address over a shorter one, and the active mode is used everywhere else. Option+Shift+K goes to the next mode, before a dictation or during it. A mode can have its own shortcut.

Messages, mails and notes have a tone from casual to formal. A message also has a degree of correction. With light corrections the words stay, and with them the tone.

## Drawing

With "Draw on the screen" switched on, two taps on Left Shift start a dictation, and holding Left Shift draws with the mouse. After the release Meetily takes a picture of that part of the screen with the drawing on it. If the dictation ends while you draw, the drawing still belongs to it. The sound is cut at the nearest pause, and the picture stands there in the text: `[image 1]`. Texts and pictures are pasted one after another. A terminal gets the path of the file instead, which Claude Code can read. This needs the permission to record the screen. The language model does not see the pictures.

## Menu bar and links

The menu has the mode, the microphone, the dictations and "Transcribe File...", which writes down a file in the active mode, into the history. Dictation works meanwhile. A dot at the icon is yellow while the microphone starts, red while something is recorded, blue while it is written and green when it is done.

| Link | What it does |
| --- | --- |
| `meetily://record` | Starts a dictation or ends it |
| `meetily://record/start`, `meetily://record/stop` | Only starts, only ends |
| `meetily://mode?key=<id>` | Makes a mode active. The IDs are in `dictation-modes.json` |
| `meetily://settings`, `meetily://history` | Opens the settings or the dictations |

Any web page can open a link. So the links that use the microphone or change the mode work only after "Let links control dictation" was switched on in the settings. Until then they open that setting.

From a shell, `open -g` keeps the program in front.

## Other sound

- **Pause** stops music and videos, see below.
- **Muffle** plays everything else through a filter that lets only low notes through. Meetily takes the sound of the other programs with a process tap, so it needs the permission for system audio. Without it the sound is lowered instead.
- **Lower** and **Mute** change the volume of the Mac.

### Pausing music

macOS does not tell other programs whether something plays, but it tells which programs make sound. If one does and does not use the microphone, Meetily sends the same command as the pause key. When its sound has ended after that, it goes on after the dictation. Music that was paused by hand in the last seconds before a dictation can start again this way, because players end their sound late. Programs that do not know the pause key, such as games, are not changed. The old volume of the Mac is kept in a file, so that it also returns after a crash.

## Privacy

- The first mode, Voice to text, works without the network.
- Of the vocabulary Claude gets only spellings, not what replacements write, such as an address. Of a page it gets the address without its parameters.
- A text for a terminal comes in one line, because a line break would run it. If a language model has written it, Return is never pressed there, nor in programs for code, which may have a terminal inside. A program that is not known counts as one of them if it calls itself a tool for developers, runs scripts or opens SSH connections.
- If you go to another program while a text is inserted, the rest of it stays on the clipboard, and Return is not pressed.
- Pictures of the screen are taken only of what was drawn on, and only with the switch on.
- Password fields are never read. Text that a password manager marks as a secret on the clipboard is never used.
- Dictated text is not written to the logs.
- Text on the clipboard is marked as temporary, so clipboard managers skip it, unless the settings say otherwise.
- The history can be deleted one by one or by age.

## Files

In the data folder of the app: `dictation.json` (settings), `dictation-modes.json`, `dictation-vocabulary.json`, `dictations/<id>.wav`, and for drawings `<id>-1.png` and `<id>-pictures.json`. The texts are in the table `dictations`.

## Code

| Part | Where |
| --- | --- |
| Links | [links.rs](../frontend/src-tauri/src/links.rs) |
| Start, stop, keys, notices | [controller.rs](../frontend/src-tauri/src/dictation/controller.rs) |
| Transcription, Claude, insertion | [process.rs](../frontend/src-tauri/src/dictation/process.rs), [speech.rs](../frontend/src-tauri/src/dictation/speech.rs), [prompt.rs](../frontend/src-tauri/src/dictation/prompt.rs) |
| Fields of other programs, clipboard, keys, sounds | `OtherApp.swift`, `DictationKeys.swift`, `Sounds.swift`, `Muffle.swift`, `Draw.swift`, `Programs.swift` in [recording-window/](../frontend/src-tauri/recording-window/) |
| Interface | [components/Dictation/](../frontend/src/components/Dictation/), [DictationContext.tsx](../frontend/src/contexts/DictationContext.tsx), pages `/dictate` and `/vocabulary` |

macOS connects the Accessibility permission with the signature of the app. A build with an ad hoc signature has to be allowed again after every update; a build signed with a certificate keeps the permission.
