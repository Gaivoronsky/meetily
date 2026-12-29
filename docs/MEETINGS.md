# Meetings

The **...** menu in the header of a finished meeting has what can be done with it later.

## Microphone

A recording takes the microphone of **Settings > Recording**. If that is the one of the system, the stars in **Settings > Dictation > Microphones** count too (macOS): the first microphone with a star that is there is used, also after the current one was disconnected. One that is crossed out is not offered in the settings and the menu bar, and is used only if there is no other. The microphone of a closed Mac is off, so another one that is connected is used then. The start page, the menu bar and the settings show the name of the microphone that the stars choose.

**Test microphone** in the same settings, and at the first start of Meetily, shows the wave of the chosen microphone and says whether a voice is heard. At the first start it begins when you allow the microphone there. The microphone is on only during the test, which ends after a minute by itself. Nothing is recorded or kept. It tests one microphone at a time: opening all of them would switch Bluetooth headphones to the sound of a phone call.

## Folder of the recordings

**Settings > Recording > Recordings folder** shows where new meetings are saved, `meetily-recordings` in the Movies folder at first, and **Change...** chooses another place, also for imports. Older meetings stay where they are and work as before. Meetily refuses a folder that it cannot write to.

If the folder is not there when a recording starts, for example on a disk that is not connected, the recording goes to the usual folder, and if that fails too, to the data folder of Meetily. If the disk gets full during a recording, the sound is kept in the memory, and Meetily tries again every 30 seconds. In all these cases the recording window and Meetily itself say so at once. If there is still no space at the stop, the sound of the meeting is not complete, and Meetily says that too. An import goes to the same places, but without a message.

## Sound of a meeting

`audio.mp4` in the folder of the meeting has your microphone and the sound of the computer mixed into one. That is what players play, in both ears.

If both were heard, as in a call, the file has a second track with the microphone on the left and the computer on the right. Meetily uses it to [tell you from the others](SPEAKERS.md#you-and-the-others-in-a-call), and to write down both sides when you speak at the same time. Players do not play it by themselves; some of them, and programs for editing sound, let you choose it. It makes the recording of a call about a third larger, 115 instead of 86 MB for an hour. Whoever gets the file gets this track too, and can hear in it what you said while others were louder. Without a call the file has only the mixed sound, unless it was recovered after a crash.

## Screen and sleep

The Mac does not go to sleep by itself during a recording, except while it is paused. The screen can still turn off and lock itself; the recording goes on then. If you want to read along in a long meeting, turn on **Settings > Recording > Keep the screen on**. It is off by default because it uses more battery, and it also works for a recording that runs already. Closing the lid or choosing **Sleep** still interrupts a recording.

## Quit during a recording

If you quit Meetily while a meeting is recorded, it asks first. **Save and Quit** stops the recording, waits until the meeting is saved and quits then. **Keep Recording** changes nothing. This is the same for **Quit** in the menu bar, Command+Q, the Dock and the end of your session; macOS says then that Meetily has interrupted the logout, so log out again after it has quit. While a meeting is being saved or a recording is discarded, there is no question, and Meetily quits when it is ready. If the meeting or its sound cannot be saved, Meetily stays open and says so.

If Meetily is ended in another way, it still puts the end of the sound into the files of the recording, and the next start offers to recover the meeting. After a crash up to 30 seconds of the sound can be missing.

**Stop** does not ask: a recording that was stopped too early can be continued. The button with the bin next to **Pause** discards a recording, as **Cancel** in the [recording window](RECORDING_WINDOW.md#discard-a-recording) does.

## Continue a meeting

**Continue recording** is for a call that goes on after a break, or a recording that was stopped too early. It starts an ordinary recording. When that is stopped, its sound and its text are added to the end of the meeting, and the times go on where the first part ended.

- First the new part is saved as a meeting of its own, and only then the two are joined. If that fails, for example because the old meeting was deleted meanwhile, both stay as they are, and a message says so.
- The sound of the first part from before, and the folder of the new part, go to the Trash of macOS. On other systems they stay in their folders.
- If **Identify speakers after recording** is on, the speakers of the whole meeting are found again. Those with a name keep it, see [SPEAKERS.md](SPEAKERS.md).
- Your notes of both parts are put together, and so are the people from the [calendar](CALLS.md#calendar).
- If summaries are written by themselves, a new one covers both parts, with the template of the old one, which stays in the [earlier summaries](#earlier-summaries). The title of the meeting stays. Without automatic summaries, **Settings > Summary > Write it again after a meeting is continued** does this only for meetings that have a summary. It is off by default: a model on the internet gets the whole meeting then without a click.
- A summary that you have changed by hand is never replaced without a question. The page says then that it is about the first part only, and **Write it again** makes a new one. This is the same if both settings are off, or if the first summary was still being written.
- One part with sound and one without cannot be joined.
- If only one part has the [second track](#sound-of-a-meeting), it is silent during the other part.
- **Cancel** in the recording window discards only the new part.

## Retranscribe

**Retranscribe...** writes the text of a recording again, with another model or language, and **Identify speakers...** also finds who said what, see [SPEAKERS.md](SPEAKERS.md). The old transcript stays until the new one is complete, also after **Cancel** and if something fails. The text of a running recording comes from the mixed sound, where the louder one covers the other. If a call has the [second track](#sound-of-a-meeting), the new text comes from both sounds apart, so words that were talked over come back.

### Retranscribe with a model of a company

This is done on your computer, unless you choose a model of Deepgram, ElevenLabs, OpenAI or Groq in the window. They are in the list if there is a key of yours for the company. It is the same as for [dictation](DICTATION.md#voice-models), and is entered there, as the voice model of a mode.

- **The sound of everybody in the meeting leaves your computer then**, not only yours, and goes to that company. The window names it before you start. You may have to ask the others first. The title, the names and your notes are not sent. What the company does with the sound is in its own terms. Deepgram would keep it and train its models with it, so Meetily asks for the opposite with every request. Deepgram can charge more for that.
- It is only for this one meeting. The next time, the window has the model of your settings again, and there is no setting that sends every meeting. The live text, imports and **Identify speakers after recording** always stay on your computer.
- Silence is left out, and the rest is sent in pieces of up to 10 minutes that end in a pause. OpenAI does not tell when the words were said, so it gets every remark alone, which takes longer.
- Who has spoken is found on your computer, as always.
- If the company is not reached, does not accept the key or does not know the language, the model that was chosen before writes the whole text on your computer, and a message says so. If that one cannot do it either, for example because it does not know the language, the old transcript stays.

## Your notes

While something is recorded, there is a field for your own notes above the recorder. The meeting gets them when it is saved, also after a crash if the recording is recovered. Later they are on the **Notes** tab, where they are saved while you type.

The model that writes the summary gets the notes together with the transcript. They tell it what matters to you and how names are written; what was said still comes from the transcript. They are not in the files of **Share...**, **Open in** and **Save as Markdown...**, and Claude does not get them over the [connection](CLAUDE_CONNECTION.md) or in the chat. But a summary can mention them. If nothing was said, a summary can be written from the notes alone.

## Templates of summaries

A template says what a summary looks like. **Settings > Summary > Template** is the one for new summaries, and a meeting can use another one. Besides notes for several kinds of meetings there are **Action Items** and **Follow-up E-mail**, a message to the other participants.

**Settings > Summary > Templates** changes them and makes new ones:

- **Instructions** say what the whole text should be, for example a letter to the client. A template can consist of that alone.
- **Sections** have a heading, an instruction and a form: text, a list, a table with the columns that you name, or one line.
- A section is left out if nothing was said about it. **Keep empty sections** is for notes with a fixed form.
- **Duplicate** in the menu of a template makes a new one out of it. If you change a template that Meetily brings, **Restore the original** takes the changes back.

The model reads the template, and writes in the language of the summary. The files are in the folder `Meetily/templates` of the application data, one for each template, and can also be written [by hand](../frontend/src-tauri/templates/README.md).

## Very short recordings

If fewer than about 25 words were said and there are no notes, no summary is written by itself. The button on the page still works.

## Earlier summaries

Every generated summary is kept. When there is more than one, a button with a clock is next to **Copy summary**. A choice there exchanges it with the current one, so nothing is lost, including changes by hand that were saved. The last 20 are kept, and they are deleted with the meeting.

## Find a meeting

The filter in the list of meetings chooses by date, length, speakers with a name, people who were invited in the [calendar](CALLS.md#calendar) and the template of the summary, also together with the search. In a terminal, `meetily meetings` and `meetily meeting 1` show the list and the last meeting, see [DICTATION.md](DICTATION.md#command-line).

## Import a transcript

**+ > Import a transcript** in the list of meetings takes a text from another program: subtitles (`.srt`, `.vtt`), a text with lines such as `[00:12] Anna: ...` or `Anna: ...`, the exports with the name and the time above each remark, and the files of **Save as Markdown...**. Sounds and videos have their own import, which also takes the screen recordings of QuickTime (`.mov`) and the voice messages of messengers (`.ogg`, `.opus`).

There is no sound, so only times and names that are in the file are known, and the meeting cannot be continued. Its date is that of the file. A name before a colon counts as a speaker if it comes more than once.

## Share and save

**Share...** (macOS) opens the system menu with AirDrop, Mail, Messages, Notes and the other programs that take a file. **Save as Markdown...** asks for a place on the disk. The file has the title, the date, the summary as it is on the page, and the transcript with times and names of speakers. Nothing leaves the Mac before you choose a program.

**Open in** (macOS) has the programs that open Markdown files, the usual one first. The program gets a copy that cannot be changed, because it does not stay: to write in it, save it somewhere else.

For **Share...** the file is written to the temporary folder of the user and replaced by the next one. The files of **Open in** are there too. When another one is opened, those that are older than a day are deleted.

## Code

| Task | File |
| --- | --- |
| Choice of the microphone | `automatic_microphone` in [recording_commands.rs](../frontend/src-tauri/src/audio/recording_commands.rs), `Settings::microphone` in [settings.rs](../frontend/src-tauri/src/dictation/settings.rs) |
| Test of the microphone | [level_monitor.rs](../frontend/src-tauri/src/audio/level_monitor.rs), [MicrophoneTest.tsx](../frontend/src/components/MicrophoneTest.tsx) |
| Folder of the recordings, and what happens without it | `recording_folders` in [recording_preferences.rs](../frontend/src-tauri/src/audio/recording_preferences.rs), [recording_saver.rs](../frontend/src-tauri/src/audio/recording_saver.rs) |
| Mixed sound and second track | [tracks.rs](../frontend/src-tauri/src/audio/tracks.rs), [incremental_saver.rs](../frontend/src-tauri/src/audio/incremental_saver.rs) |
| Retranscribing, also by a company | [retranscription.rs](../frontend/src-tauri/src/audio/retranscription.rs), [cloud.rs](../frontend/src-tauri/src/dictation/cloud.rs), [RetranscribeDialog.tsx](../frontend/src/components/MeetingDetails/RetranscribeDialog.tsx) |
| Staying awake | [awake.rs](../frontend/src-tauri/src/audio/awake.rs), [recording_manager.rs](../frontend/src-tauri/src/audio/recording_manager.rs) |
| Quitting during a recording | [quit.rs](../frontend/src-tauri/src/quit.rs), [Quit.swift](../frontend/src-tauri/recording-window/Quit.swift), `keep_for_recovery` in [recording_commands.rs](../frontend/src-tauri/src/audio/recording_commands.rs) |
| Joining the sound, the text and the speakers | [join.rs](../frontend/src-tauri/src/audio/join.rs) |
| Which meeting a recording continues | [continueMeeting.ts](../frontend/src/lib/continueMeeting.ts), [useRecordingStop.ts](../frontend/src/hooks/useRecordingStop.ts) |
| Notes | [meeting_notes.rs](../frontend/src-tauri/src/meeting_notes.rs), [NotesPanel.tsx](../frontend/src/components/MeetingDetails/NotesPanel.tsx), [recordingNotes.ts](../frontend/src/lib/recordingNotes.ts) |
| Templates | [templates/](../frontend/src-tauri/src/summary/templates/), [SummaryTemplates.tsx](../frontend/src/components/SummaryTemplates.tsx), [SummaryTemplateEditor.tsx](../frontend/src/components/SummaryTemplateEditor.tsx) |
| Automatic summaries: too short, or of a continued meeting | [page.tsx](../frontend/src/app/meeting-details/page.tsx), [summaryInput.ts](../frontend/src/lib/summaryInput.ts), `mark_first_part_only` in [summary.rs](../frontend/src-tauri/src/database/repositories/summary.rs) |
| Earlier summaries | [summary.rs](../frontend/src-tauri/src/database/repositories/summary.rs), [SummaryVersionsMenu.tsx](../frontend/src/components/MeetingDetails/SummaryVersionsMenu.tsx) |
| Formats of sounds and videos | [constants.rs](../frontend/src-tauri/src/audio/constants.rs), [decoder.rs](../frontend/src-tauri/src/audio/decoder.rs) |
| Import of a text | [text_import.rs](../frontend/src-tauri/src/text_import.rs) |
| Filter | [search.ts](../frontend/src/components/Meetings/search.ts), [MeetingFilterMenu.tsx](../frontend/src/components/Meetings/MeetingFilterMenu.tsx) |
| Markdown file, the sharing menu and **Open in** | [export.rs](../frontend/src-tauri/src/export.rs), [Share.swift](../frontend/src-tauri/recording-window/Share.swift), [Programs.swift](../frontend/src-tauri/recording-window/Programs.swift), [OpenIn.tsx](../frontend/src/components/MeetingDetails/OpenIn.tsx), [useCopyOperations.ts](../frontend/src/hooks/meeting-details/useCopyOperations.ts) |
