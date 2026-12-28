# Finished meetings

The **...** menu in the header of a meeting has what can be done with it later.

## Continue a meeting

**Continue recording** is for a call that goes on after a break, or a recording that was stopped too early. It starts an ordinary recording. When that is stopped, its sound and its text are added to the end of the meeting, and the times go on where the first part ended.

- First the new part is saved as a meeting of its own, and only then the two are joined. If that fails, for example because the old meeting was deleted meanwhile, both stay as they are, and a message says so.
- The sound of the first part from before, and the folder of the new part, go to the Trash of macOS. On other systems they stay in their folders.
- If **Identify speakers after recording** is on, the speakers of the whole meeting are found again. Those with a name keep it, see [SPEAKERS.md](SPEAKERS.md).
- Your notes of both parts are put together.
- An existing summary is not changed, because you may have edited it. Generate it again to include the new part. Without a summary the automatic one covers both parts.
- One part with sound and one without cannot be joined.
- **Cancel** in the recording window discards only the new part.

## Your notes

While something is recorded, there is a field for your own notes above the recorder. The meeting gets them when it is saved, also after a crash if the recording is recovered. Later they are on the **Notes** tab, where they are saved while you type.

The model that writes the summary gets the notes together with the transcript. They tell it what matters to you and how names are written; what was said still comes from the transcript. They are not in the files of **Share...** and **Save as Markdown...**, and Claude does not get them over the [connection](CLAUDE_CONNECTION.md) or in the chat. But a summary can mention them.

## Earlier summaries

Every generated summary is kept. When there is more than one, a button with a clock is next to **Copy summary**. A choice there exchanges it with the current one, so nothing is lost, including changes by hand that were saved. The last 20 are kept, and they are deleted with the meeting.

## Find a meeting

The filter in the list of meetings chooses by date, length and speakers with a name, also together with the search. In a terminal, `meetily meetings` and `meetily meeting 1` show the list and the last meeting, see [DICTATION.md](DICTATION.md#command-line).

## Share and save

**Share...** (macOS) opens the system menu with AirDrop, Mail, Messages, Notes and the other programs that take a file. **Save as Markdown...** asks for a place on the disk. The file has the title, the date, the summary as it is on the page, and the transcript with times and names of speakers. Nothing leaves the Mac before you choose a program.

For **Share...** the file is written to the temporary folder of the user and replaced by the next one.

## Code

| Task | File |
| --- | --- |
| Joining the sound, the text and the speakers | [join.rs](../frontend/src-tauri/src/audio/join.rs) |
| Which meeting a recording continues | [continueMeeting.ts](../frontend/src/lib/continueMeeting.ts), [useRecordingStop.ts](../frontend/src/hooks/useRecordingStop.ts) |
| Notes | [meeting_notes.rs](../frontend/src-tauri/src/meeting_notes.rs), [NotesPanel.tsx](../frontend/src/components/MeetingDetails/NotesPanel.tsx), [recordingNotes.ts](../frontend/src/lib/recordingNotes.ts) |
| Earlier summaries | [summary.rs](../frontend/src-tauri/src/database/repositories/summary.rs), [SummaryVersionsMenu.tsx](../frontend/src/components/MeetingDetails/SummaryVersionsMenu.tsx) |
| Filter | [search.ts](../frontend/src/components/Meetings/search.ts), [MeetingFilterMenu.tsx](../frontend/src/components/Meetings/MeetingFilterMenu.tsx) |
| Markdown file and the sharing menu | [export.rs](../frontend/src-tauri/src/export.rs), [Share.swift](../frontend/src-tauri/recording-window/Share.swift), [useCopyOperations.ts](../frontend/src/hooks/meeting-details/useCopyOperations.ts) |
