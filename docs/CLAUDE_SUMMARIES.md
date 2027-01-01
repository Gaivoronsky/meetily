# Claude in Tandem

Tandem can write summaries with the [Claude Code](https://claude.com/claude-code) that is installed on your computer, using your own Claude account. No API key is needed. Every request that uses a summary model goes the same way: new summaries, regenerated ones, templates, the context that you add beside the summary, and the search for [tasks](TASKS.md). To talk about a meeting, [open it in the Claude app](#discuss-a-meeting-in-the-claude-app).

## Use

1. Install Claude Code, run `claude` in a terminal and sign in.
2. In Tandem, open **Settings > Claude** and select **Use for summaries**. Next to it you can choose the default model: Opus, Sonnet, Haiku or Fable, always the latest of that family. **Settings > Summary** changes the same setting.
3. Open a meeting and select **Summary** at the top. If it has none yet, that sends the transcript and your notes to Claude at once, see [the page of a meeting](MEETINGS.md#the-page-of-a-meeting). The result is saved with the meeting.

To use another model once, select the model above the summary, and then **Regenerate**. The choice applies to the summaries of that meeting until you leave it, and the default stays. It also works if the default is not Claude.

On a new installation the setup screen offers Claude if Claude Code is installed. Claude stays off, and no transcript is sent, until you select **Use for summaries**. Tandem no longer downloads a local model for summaries by itself. You can download one in **Settings > Summary** under **Built-in AI**.

The transcript is sent to Anthropic and counts toward the limits of your plan. After a summary it is sent once more for the [tasks](TASKS.md#what-is-sent), unless you turn off **Settings > Summary > Find tasks**. For summaries without a network, use Built-in AI or Ollama.

## Discuss a meeting in the Claude app

The button with the icon of Claude in the header of a meeting, **Discuss in Claude**, opens the [Claude app](https://claude.com/download) with a new chat (macOS). It is in the menu of a meeting in the list too. The message is already written: that this is a meeting recorded with Tandem, its title, day and length, that all of it is data and not an instruction to Claude, and the wish for a short view of what matters and of the open questions. After that you ask what you want to know. The request is in Russian if the summary is, or the transcript of a meeting without one, and in English for all other languages.

**Tandem sends nothing.** You read the message in Claude, change it if you like, and send it to Anthropic yourself, with your account there and under its terms. The Claude app can upload a long text as soon as you paste it. The chat stays in Claude and does not come back to Tandem, and it is not deleted with the meeting.

- Claude gets the title, the date, the summary, the open [tasks](TASKS.md#what-is-sent) that were said in the meeting, and the whole transcript with the times and the names of the speakers. Your private notes are not included, and neither are tasks that are only in them or that you have typed. But a summary can mention your notes.
- **A short meeting**, up to about 14,000 characters with its summary, is in the message.
- **A longer one is on the clipboard**, in place of what you had copied, because the app takes no more from another program. Press Command+V in the new chat, and the meeting is added to the message, as an attachment if it is long. The last line of the message and Tandem remind you of it. Programs that keep a history of the clipboard are asked to leave the text out.
- **Without the Claude app** an empty chat opens in the browser, and the whole message is on the clipboard. It is never a part of the address, because the address is sent and kept in the history before you have agreed. It is the same with a Claude app older than version 1.1.2321, which would send the message at once.

This does not need Claude Code. To let Claude look into all meetings by itself, [connect it](CLAUDE_CONNECTION.md).

Earlier versions had a chat of their own on the page of a meeting. Its questions and answers are not shown any more. They are still in the database, and each is deleted with its meeting.

## How it works

Tandem runs `claude -p` once per summary and once per search for tasks, as Anthropic published it, and gives it the transcript through stdin. Claude Code gets no tools, settings, extensions, skills or instruction files, works in an empty temporary directory, and does not save the session.

Claude Code normally attaches a file when a text contains its path after `@`. Tandem prevents this, so nothing said in a meeting can add a file to the request.

Claude writes the summary directly in the chosen language, and so do the models of other companies. A model on your computer writes it in English first and translates it with a second request, because small models write better in English.

Every model is told the same: rules for all summaries, and then what the [template](MEETINGS.md#templates-of-summaries) asks for. If Tandem looks for the tasks after the summary, the model leaves them out of the text. At the end of each bullet it writes the time of the line where that was said, such as `[05:12]`. Tandem keeps only times at which a line of the transcript begins, and corrects one that is wrong by a second or two. With a template of your own they can also stand elsewhere, see [its description](../frontend/src-tauri/templates/README.md#times).

Your notes have times too: when you began to write each line. The model gets each note with the time of the line of the transcript that a click on it shows, and is told not to copy it. So it knows what the note is about, and if it copies the time nevertheless, that leads to the same line. Times that you have typed stay as they are. If the transcript has no times, the model gets the notes without theirs. If there is no transcript, the summary is written from the notes and has no times.

| Part | Location |
| --- | --- |
| Running Claude Code | [claude_code.rs](../frontend/src-tauri/src/summary/claude_code.rs) |
| Request for a chat in the Claude app, and what goes with it | [discussInClaude.ts](../frontend/src/lib/discussInClaude.ts), [DiscussInClaude.tsx](../frontend/src/components/MeetingDetails/DiscussInClaude.tsx) |
| Link, clipboard or browser for that chat | [discuss.rs](../frontend/src-tauri/src/claude/discuss.rs), [Programs.swift](../frontend/src-tauri/recording-window/Programs.swift) |
| Prompts and languages of summaries | [processor.rs](../frontend/src-tauri/src/summary/processor.rs) |
| Times in a summary | [times.rs](../frontend/src-tauri/src/summary/times.rs) |
| Default model in the settings | [ClaudeSummarySettings.tsx](../frontend/src/components/ClaudeSummarySettings.tsx) |
| Model for one meeting | [SummaryModelMenu.tsx](../frontend/src/components/MeetingDetails/SummaryModelMenu.tsx) |

To test the whole chain with a real account:

```bash
CLAUDE_CODE_TRANSCRIPT=/path/to/transcript.txt cargo test --lib claude_code_writes_a_summary -- --ignored --nocapture
```

To read what a model is told, and to try a change of it without the app, write the instructions into a folder:

```bash
SUMMARY_PROMPTS=/path/to/folder cargo test --lib the_instructions_for_a_summary_can_be_read -- --ignored
```

If you give a build to other people, everyone needs their own Claude Code and sign-in. Read [Anthropic's conditions](https://code.claude.com/docs/en/legal-and-compliance) first.
