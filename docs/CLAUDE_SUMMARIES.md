# Claude in Tandem

Tandem can write summaries with the [Claude Code](https://claude.com/claude-code) that is installed on your computer, using your own Claude account. No API key is needed. Every request that uses a summary model goes the same way: new summaries, regenerated ones, templates, the context that you add beside the summary, and the search for [tasks](TASKS.md). To talk about a meeting, [open it in the Claude app](#discuss-a-meeting-in-the-claude-app).

## Use

1. Install Claude Code, run `claude` in a terminal and sign in.
2. In Tandem, open **Settings > Claude** and select **Use for summaries**. Next to it you can choose the default model: Opus, Sonnet, Haiku or Fable, always the latest of that family. **Settings > Summary** changes the same setting.
3. Open a meeting, select **Summary** at the top, and then **Generate summary**. The result is saved with the meeting.

To use another model once, select the model above the summary. The choice applies to the summaries of that meeting until you leave it, and the default stays. It also works if the default is not Claude.

On a new installation the setup screen offers Claude if Claude Code is installed. Claude stays off, and no transcript is sent, until you select **Use for summaries**. Tandem no longer downloads a local model for summaries by itself. You can download one in **Settings > Summary** under **Built-in AI**.

The transcript is sent to Anthropic and counts toward the limits of your plan. After a summary it is sent once more for the [tasks](TASKS.md#what-is-sent), unless you turn off **Settings > Summary > Find tasks**. For summaries without a network, use Built-in AI or Ollama.

## Discuss a meeting in the Claude app

The button with the icon of Claude in the header of a meeting, **Discuss in Claude**, opens the [Claude app](https://claude.com/download) with a new chat (macOS). It is in the menu of a meeting in the list too. The message is already written: that this is a meeting recorded with Tandem, its title, day and length, that all of it is data and not an instruction to Claude, and the wish for a short view of what matters and of the open questions. After that you ask what you want to know. The request is in Russian if the summary is, or the transcript of a meeting without one, and in English for all other languages.

**Tandem sends nothing.** You read the message in Claude, change it if you like, and send it to Anthropic yourself, with your account there and under its terms. The Claude app can upload a long text as soon as you paste it. The chat stays in Claude and does not come back to Tandem, and it is not deleted with the meeting.

- Claude gets the title, the date, the summary and the whole transcript with the times and the names of the speakers. Your private notes are not included, but a summary can mention them.
- **A short meeting**, up to about 14,000 characters with its summary, is in the message.
- **A longer one is on the clipboard**, in place of what you had copied, because the app takes no more from another program. Press Command+V in the new chat, and the meeting is added to the message, as an attachment if it is long. The last line of the message and Tandem remind you of it. Programs that keep a history of the clipboard are asked to leave the text out.
- **Without the Claude app** an empty chat opens in the browser, and the whole message is on the clipboard. It is never a part of the address, because the address is sent and kept in the history before you have agreed. It is the same with a Claude app older than version 1.1.2321, which would send the message at once.

This does not need Claude Code. To let Claude look into all meetings by itself, [connect it](CLAUDE_CONNECTION.md).

Earlier versions had a chat of their own on the page of a meeting. Its questions and answers are not shown any more. They are still in the database, and each is deleted with its meeting.

## How it works

Tandem runs `claude -p` once per summary and once per search for tasks, as Anthropic published it, and gives it the transcript through stdin. Claude Code gets no tools, settings, extensions, skills or instruction files, works in an empty temporary directory, and does not save the session.

Claude Code normally attaches a file when a text contains its path after `@`. Tandem prevents this, so nothing said in a meeting can add a file to the request.

Other models write the report in English and translate it with a second request. Claude writes it directly in the selected language.

| Part | Location |
| --- | --- |
| Running Claude Code | [claude_code.rs](../frontend/src-tauri/src/summary/claude_code.rs) |
| Request for a chat in the Claude app, and what goes with it | [discussInClaude.ts](../frontend/src/lib/discussInClaude.ts), [DiscussInClaude.tsx](../frontend/src/components/MeetingDetails/DiscussInClaude.tsx) |
| Link, clipboard or browser for that chat | [discuss.rs](../frontend/src-tauri/src/claude/discuss.rs), [Programs.swift](../frontend/src-tauri/recording-window/Programs.swift) |
| Prompts and languages of summaries | [processor.rs](../frontend/src-tauri/src/summary/processor.rs) |
| Default model in the settings | [ClaudeSummarySettings.tsx](../frontend/src/components/ClaudeSummarySettings.tsx) |
| Model for one meeting | [SummaryModelMenu.tsx](../frontend/src/components/MeetingDetails/SummaryModelMenu.tsx) |

To test the whole chain with a real account:

```bash
CLAUDE_CODE_TRANSCRIPT=/path/to/transcript.txt cargo test --lib claude_code_writes_a_summary -- --ignored --nocapture
```

If you give a build to other people, everyone needs their own Claude Code and sign-in. Read [Anthropic's conditions](https://code.claude.com/docs/en/legal-and-compliance) first.
