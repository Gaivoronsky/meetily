# Dictation

macOS only. Press Option+Space in any program, speak, press it again: the text appears where the cursor is. Holding the keys works too: the dictation ends with the release. Esc discards it, after 30 seconds with a question.

## What happens

1. The microphone of the recording settings is opened. If none is chosen there, it is the first one with a star, otherwise the one of the system. The sound is also written to the disk every few seconds, so that it survives a crash: then it is in the history after the next start. If the microphone goes away or another one is chosen in the menu bar, the dictation goes on with the next one. The screen stays on, and the [recording window](RECORDING_WINDOW.md) shows its wave. A soft sound is played, and music and videos are paused.
2. After the stop the sound is saved, made as loud as in a meeting and transcribed. That happens on this Mac with the model of the transcription settings, unless the mode has a [voice model of a company](#voice-models). Sounds such as “uh” are left out. Spellings of the vocabulary help Whisper and the companies to hear them.
3. Replacements of the vocabulary are applied, and once more to what Claude writes.
4. If the mode asks for it, Claude Code rewrites the text. If that fails or takes more than a minute, the transcribed text is used.
5. The text is saved in the history, then pasted into the field that has the cursor now. Meetily knows when the program has taken the text from the clipboard, and puts the old content back after that, unless you have copied something else meanwhile. The key for sending, or Shift held alone at this moment, also presses Return.

A dictation during a meeting works. The microphone of the meeting is silent meanwhile, and other sound is not changed.

Without the Accessibility permission, or when the cursor is in no text field, the text stays on the clipboard and the window says so. The same happens if the program does not take the text within 4 seconds. A field that cannot be changed gets the text too, because some programs only claim this, but then it also stays on the clipboard.

Chrome and other browsers made from Chromium tell about the fields of a page only after they were asked once, which Meetily does. VS Code and its relatives are not asked: they would switch to their mode for screen readers. There Meetily knows neither the text before the cursor nor the selection.

A click on the wave shows the words while you speak. For that the last 20 seconds are transcribed again and again, which costs battery.

## Modes

| Preset | Text goes to Claude | Context |
| --- | --- | --- |
| Voice to text | no | none |
| Message, Mail, Note | yes | none |
| Super | yes | application, selected text, copied text |
| Custom | yes, with own instructions | what is switched on |

"Claude" stands here for the language model of the mode: a model of Claude Code, or the one that writes the summaries, which can run on this computer.

**Application** is the program, the title of its window, the address of the page, up to 1500 letters before the cursor, the name of the user on this Mac and the time. What was sent to the language model is in the details of each dictation.

A mode can belong to programs, sites and kinds of programs, such as all mail programs. A site wins over its browser, a longer address over a shorter one, a name over a kind, and the active mode is used everywhere else. A mode can have its own shortcut.

To change the mode, before a dictation or during it, hold Option+Shift and press K: the window shows the list, every press goes one further, and the release chooses. Esc keeps the mode as it was. A shortcut without Option, Command, Control or Shift goes to the next mode at once. The list also opens with a click on the name of the mode; then the arrow keys, Return and the numbers 1 to 9 choose, as long as the pointer is over the window.

Messages, mails and notes have a tone from casual to formal. A message also has a degree of correction. With light corrections the words stay, and with them the tone.

More in a mode:

- **Tell speakers apart**: the text is a transcript with “Speaker 1” and so on, see [SPEAKERS.md](SPEAKERS.md). No language model changes it.
- **Also the sound of the Mac**: what a video or a call plays is written down with your voice. Other sound goes on then. An answer to a coding agent never has it.
- **Translate to English**, if the transcription model is a Whisper model that can.

## Voice models

| Company | Model | Gets the vocabulary |
| --- | --- | --- |
| Deepgram | Nova-3 | yes |
| ElevenLabs | Scribe v3 | no, it costs extra there |
| OpenAI | GPT Transcribe | yes |
| Groq | Whisper v3, Whisper v3 Turbo | yes |

A mode that uses one sends the sound of its dictations to that company, with the key from your account there. Pauses at the start and the end are cut off before, and silence is not sent at all. If the company needs more than 6 seconds for the answer, the window says that the connection is slow. After three failures, or without a key, the model on this Mac writes the text, and the history says so. The live text in the window always comes from this Mac.

The keys are in the database of the app, as those for summaries. The interface only learns whether there is one.

## Drawing

With "Draw on the screen" switched on, two taps on Left Shift start a dictation, and holding Left Shift draws with the mouse. After the release Meetily takes a picture of that part of the screen with the drawing on it. If the dictation ends while you draw, the drawing still belongs to it. The sound is cut at the nearest pause, and the picture stands there in the text: `[image 1]`. Texts and pictures are pasted one after another. If a program takes no pictures, the text comes without them, Return is not pressed, and the window says so. A terminal gets the path of the file instead, which Claude Code can read. This needs the permission to record the screen. The language model does not see the pictures.

## History

An open dictation has its sound, the text as it was spoken, and its sentences with their times: a click plays from there. The transcription models do not tell times, so these are estimated from the pauses and the length of the sentences, and can be a second off. With speakers they are exact at each change.

“Dictated” on Home opens the statistics: words, speed, days in a row, programs, and the time that was saved compared with typing. The own speed of typing can be measured there. “Copy as picture” makes a card with these numbers and no texts.

## Menu bar and links

The menu has the mode, the microphone, the dictations and "Transcribe File...", which writes down a file in the active mode, into the history. Files can also be opened with Meetily in the Finder. Dictation works meanwhile. A dot at the icon is yellow while the microphone starts, red while something is recorded, blue while it is written and green when it is done.

| Link | What it does |
| --- | --- |
| `meetily://record` | Starts a dictation or ends it |
| `meetily://record/start`, `meetily://record/stop` | Only starts, only ends |
| `meetily://mode?key=<id>` | Makes a mode active. The IDs are in `dictation-modes.json` |
| `meetily://settings`, `meetily://history` | Opens the settings or the dictations |

Any web page can open a link. So the links that use the microphone or change the mode work only after "Let links control dictation" was switched on in the settings. Until then they open that setting.

From a shell, `open -g` keeps the program in front.

## Command line

Settings > General > The command “meetily” puts a small script to `~/.local/bin/meetily`.

```
meetily history 5
meetily search budget --json
meetily last | pbcopy
meetily words add "my address" Example Street 1
meetily transcribe interview.mp3
meetily meetings
meetily meeting 1 > last-meeting.md
meetily record
```

Reading works while the app is closed. `transcribe` starts the app, which writes the text in the active mode. `record`, `start`, `stop` and `mode` are the links above and need the same setting.

## Other sound

- **Pause** stops music and videos, see below.
- **Muffle** plays everything else through a filter that lets only low notes through. Meetily takes the sound of the other programs with a process tap, so it needs the permission for system audio. Without it the sound is lowered instead.
- **Lower** and **Mute** change the volume of the Mac.

### Pausing music

macOS does not tell other programs whether something plays, but it tells which programs make sound. If one does and does not use the microphone, Meetily sends the same command as the pause key. When its sound has ended after that, it goes on after the dictation. Music that was paused by hand in the last seconds before a dictation can start again this way, because players end their sound late. Programs that do not know the pause key, such as games, are not changed. The old volume of the Mac is kept in a file, so that it also returns after a crash.

## Privacy

- The first mode, Voice to text, works without the network. The sound leaves this Mac only in modes with a voice model of a company.
- Of the vocabulary Claude gets only spellings, not what replacements write, such as an address. Of a page it gets the address without its parameters.
- A text for a terminal comes in one line, because a line break would run it. The same is true for programs for code that do not tell about their field, and for other computers on the screen.
- Return is pressed only in the program where you have pressed the key for sending. If you go to another one before the text is ready, the text comes there without Return.
- If a language model has written the text, or if it has the sound of the Mac or several speakers, Return is never pressed in a terminal or in a program for code. With words of others in it, such as the text of a page, it is pressed only in mail, messengers, social networks and programs for writing, as far as Meetily knows them. Everywhere else the window says that the text was not sent, so that you can read it first.
- A program that is not known counts as one for code if it calls itself a tool for developers, runs scripts or opens SSH connections.
- If you go to another program while a text is inserted, the rest of it stays on the clipboard, and Return is not pressed. A text that is typed key by key can lose up to 20 letters to the other program at this moment. The rest on the clipboard begins with them.
- Pictures of the screen are taken only of what was drawn on, and only with the switch on.
- Password fields are never read. While any program hides the keyboard from the others, as for a password, Meetily reads nothing from any field. Then it knows neither the text before the cursor nor the selection. Text that a password manager marks as a secret on the clipboard is never used.
- Dictated text is not written to the logs.
- Text on the clipboard is marked as temporary, so clipboard managers skip it, unless the settings say otherwise.
- The history also keeps what the language model was asked, with the selected or copied text that it got. It can be deleted one by one, several at once or by age, always with the sound and the pictures.

## Files

In the data folder of the app: `dictation.json` (settings), `dictation-modes.json`, `dictation-vocabulary.json`, `dictations/<id>.wav`, and for drawings `<id>-1.png` and `<id>-pictures.json`. The texts are in the table `dictations`.

## Code

| Part | Where |
| --- | --- |
| Links | [links.rs](../frontend/src-tauri/src/links.rs) |
| Start, stop, keys, notices | [controller.rs](../frontend/src-tauri/src/dictation/controller.rs) |
| Transcription, Claude, insertion | [process.rs](../frontend/src-tauri/src/dictation/process.rs), [speech.rs](../frontend/src-tauri/src/dictation/speech.rs), [cloud.rs](../frontend/src-tauri/src/dictation/cloud.rs), [segments.rs](../frontend/src-tauri/src/dictation/segments.rs), [prompt.rs](../frontend/src-tauri/src/dictation/prompt.rs) |
| Kinds of programs | [categories.rs](../frontend/src-tauri/src/dictation/categories.rs) |
| Command line | [cli.rs](../frontend/src-tauri/src/cli.rs) |
| Fields of other programs, clipboard, keys, sounds | `OtherApp.swift`, `DictationKeys.swift`, `Sounds.swift`, `Muffle.swift`, `Draw.swift`, `Microphone.swift`, `Programs.swift` in [recording-window/](../frontend/src-tauri/recording-window/) |
| Interface | [components/Dictation/](../frontend/src/components/Dictation/), [DictationContext.tsx](../frontend/src/contexts/DictationContext.tsx), pages `/dictate` and `/vocabulary` |

macOS connects the Accessibility permission with the signature of the app. A build with an ad hoc signature has to be allowed again after every update; a build signed with a certificate keeps the permission.
