# Claude in Meetily

Meetily can write summaries and answer questions about a meeting with the [Claude Code](https://claude.com/claude-code) that is installed on your computer, using your own Claude account. No API key is needed. Every request that uses a summary model goes the same way: new summaries, regenerated ones, templates, and the context that you add below the transcript.

## Use

1. Install Claude Code, run `claude` in a terminal and sign in.
2. In Meetily, open **Settings > Claude** and select **Use for Summaries**. Next to it you can choose the default model: Opus, Sonnet, Haiku or Fable, always the latest of that family. **Settings > Summary** changes the same setting.
3. Open a meeting and select **Generate Summary**. The result is saved with the meeting.

To use another model once, select **AI Model** (the gear) in the meeting. The choice applies to the summaries of that meeting until you leave it, and the default stays. It also works if the default is not Claude.

On a new installation the setup screen offers Claude if Claude Code is installed. Claude stays off, and no transcript is sent, until you select **Use for Summaries**. Meetily no longer downloads a local model for summaries by itself. You can download one in **Settings > Summary** under **Built-in AI**.

The transcript is sent to Anthropic and counts toward the limits of your plan. For summaries without a network, use Built-in AI or Ollama.

## Ask about a meeting

Open a meeting, select **Chat** next to **Summary**, and ask, for example, who promised what, or for a draft of a message to the participants. The answers are saved with the meeting and deleted with it. You can leave the meeting while Claude is answering.

The chat always uses Claude, also if another model writes the summaries. It starts with the default model from the settings; you can choose another one below the question. Each question sends the transcript, the summary and the chat to Anthropic. Nothing is sent until you ask.

The chat knows only the open meeting. To ask about all meetings, [connect Claude to Meetily](CLAUDE_CONNECTION.md).

The summary button turns to a clay color and a small listener with headphones appears wherever Claude works. The character is Meetily's own, not the mascot of Claude, which belongs to Anthropic.

## How it works

Meetily runs `claude -p` once per summary or question, as Anthropic published it, and gives it the transcript through stdin. Claude Code gets no tools, settings, extensions, skills or instruction files, works in an empty temporary directory, and does not save the session.

Claude Code normally attaches a file when a text contains its path after `@`. Meetily prevents this, so nothing said in a meeting can add a file to the request.

Other models write the report in English and translate it with a second request. Claude writes it directly in the selected language.

| Part | Location |
| --- | --- |
| Running Claude Code | [claude_code.rs](../frontend/src-tauri/src/summary/claude_code.rs) |
| Chat: context, storage | [meeting_chat.rs](../frontend/src-tauri/src/meeting_chat.rs) |
| Chat: interface | [ChatPanel.tsx](../frontend/src/components/MeetingDetails/ChatPanel.tsx), [useMeetingChat.ts](../frontend/src/hooks/meeting-details/useMeetingChat.ts) |
| Prompts and languages of summaries | [processor.rs](../frontend/src-tauri/src/summary/processor.rs) |
| Default model in the settings | [ClaudeSummarySettings.tsx](../frontend/src/components/ClaudeSummarySettings.tsx) |
| Model for one meeting | [SummaryModelMenu.tsx](../frontend/src/components/MeetingDetails/SummaryModelMenu.tsx) |

To test the whole chain with a real account:

```bash
CLAUDE_CODE_TRANSCRIPT=/path/to/transcript.txt cargo test --lib claude_code_writes_a_summary -- --ignored --nocapture
```

If you give a build to other people, everyone needs their own Claude Code and sign-in. Read [Anthropic's conditions](https://code.claude.com/docs/en/legal-and-compliance) first.
