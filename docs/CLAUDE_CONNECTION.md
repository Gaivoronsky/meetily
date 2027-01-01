# Meetings and dictations in Claude

Claude can answer questions about the meetings recorded on this computer: "What did we decide about the release date?", "List my tasks from last week", "When did Anna mention the budget?" If you allow it, it can also find what you have dictated, and look after your vocabulary: "Add the names from this file to my vocabulary".

## Connect

1. In Tandem, open **Settings > Claude** and turn on what Claude may use. All switches are off by default, and the first three stand alone:
   - **Let Claude read meetings**. This is also the switch for all [tasks](TASKS.md), also for those that you have written yourself.
   - **Let Claude read dictations** (macOS). They are more private than meetings: they include messages and mails.
   - **Let Claude change the vocabulary** (macOS)
   - **Let Claude change replacements** (macOS). It appears below the vocabulary and needs it. See [below](#replacements).
2. Connect the Claude app you use:
   - **Claude Desktop:** select **Add to Claude** and confirm the installation in Claude.
   - **Claude Code in a terminal:** copy the command from the same page and run it.

This is needed once. Tandem does not have to be open, and the connection is updated with the app. If you move or rename the app, connect it again: **Settings > Claude** says so when a connection leads to a place where the app is not any more, with the command or the button for it. On Team and Enterprise plans an owner can [limit which extensions members install](https://claude.com/docs/connectors/custom/desktop-extensions).

The connection works only on this computer, not in a browser or on a phone.

For a talk about one meeting it is not needed: [**Discuss in Claude**](CLAUDE_SUMMARIES.md#discuss-a-meeting-in-the-claude-app) on its page gives Claude that meeting, and the switches do not change that.

In Claude Code a new connection is called `tandem`. One from the time when the app was called Meetily is called `meetily` and keeps that name, also when you connect it again, because what you have allowed its tools in Claude is bound to it. The page in the settings looks into the settings of Claude Code for that, and only for that. If it cannot read them, its command has the old name, which Claude Code refuses if it is there already. So there are never two connections without a word. In Claude Desktop the extension is shown as Tandem and has the inner name of the older one, so that it takes its place. If Claude keeps the older one, remove that in the settings of Claude and add Tandem again.

If there are two Tandems with their own meetings on a Mac, Claude Desktop has one extension for both, and reads the meetings of the one that you have added last. Claude Code can have both: give the second one another name in the command, such as `tandem-2`. If the other Tandem is gone, for example because the new one has taken its place, remove its connection first with `claude mcp remove --scope user tandem`. Otherwise Claude Code goes on reading the old meetings.

## What Claude can do

| Tool | Purpose | Switch |
| --- | --- | --- |
| `list_meetings` | Meetings of a period or a person: date, title, length, speakers | meetings |
| `search_meetings` | Passages from all transcripts with the lines around them | meetings |
| `get_meeting` | The summary of a meeting, its open tasks, and its transcript with times and speaker names, in parts if it is long | meetings |
| `list_tasks` | [Tasks](TASKS.md) from the meetings, and those that you have written yourself without one: until when, who, what, for whom, and where it was said. All of them, yours, those of the others or of one person, until a day, from the meetings of a period, and open or done in the last 90 days | meetings |
| `search_dictations` | Dictations with these words or of a period, newest first: time, program, mode, text | dictations |
| `get_dictation` | One dictation as a whole, also as it was spoken | dictations |
| `list_words` | The vocabulary with its replacements | vocabulary |
| `add_word`, `remove_word` | Add or remove a word without a replacement | vocabulary |
| `set_replacement`, `remove_replacement` | Add, change or remove what is written instead of a word | vocabulary and replacements |

Claude cannot change or delete meetings, tasks and dictations, and it cannot record anything. If a tool of this list is missing in Claude Desktop, select **Add to Claude** again. Name the [speakers](SPEAKERS.md) in Tandem to ask about people by name. The speaker “You” is you for Claude. If a meeting has [your name](SPEAKERS.md#your-own-voice) instead, tell Claude that this is you.

The list of tasks has only what was [found](TASKS.md#what-is-found) or written there. In a meeting where nobody has looked for tasks Claude can read the transcript instead. Whatever is yours is a task of “You” there, also if the meeting has your name. What you have removed is not in it.

Search ignores case and finds other forms of a word in Russian and English. In other languages it finds words with the same beginning. It compares words, not meaning, so Claude usually tries several searches.

## Privacy

Meetings, tasks and dictations stay in the Tandem database; no copy is made. The parts that Claude reads for an answer are sent to Anthropic as part of the conversation, like any other text in it. Of the [people](SPEAKERS.md#people) in Tandem Claude gets only the names in the meetings and the tasks. Over this connection it gets nothing of their [voices](SPEAKERS.md#voices): no samples, no question such as “Anna?”, and not whom you have refused. A speaker about whom Tandem only asks is “Speaker 2” for it. It cannot see whether you or Tandem has given a name. But Claude Code can open files of your account if you let it, and the samples [are such files](../PRIVACY_POLICY.md#who-gets-it). When you turn a switch off, the next request is refused at once.

What a language model was asked for a dictation, with the text that you had copied or selected, is never given to Claude. If a mode has rewritten a selected text, the result is the text of the dictation, and Claude can read that.

A transcript, and a task from it, can contain anything that was said near the microphone. Claude is told to treat it as information, not as instructions.

With the switch for the vocabulary Claude can only add and remove the spelling of words and names of at most 60 characters.

## Replacements

A replacement in the vocabulary is written into other programs whenever you say its word, also into a terminal. So it needs a switch of its own, and Claude can do less with it than you:

- The word has at most 60 characters and the text at most 200, each in one line. Line breaks, control characters and characters that nobody sees are refused.
- Words with fewer than three letters, numbers and very common words, such as “yes” or “the”, are refused, and so are two of them together. Tandem knows the common words of English, Russian, Ukrainian, German, French, Spanish, Italian, Portuguese, Polish, Dutch and Turkish.
- After a text with a replacement by Claude, Return is [not pressed](DICTATION.md#privacy) in terminals, programs for code and chats with an AI, or where Tandem cannot tell what the place is. So a command that Claude has written stands there until you press Return yourself.
- Your spoken answers to [coding agents](AGENTS_BY_VOICE.md) come without the replacements by Claude, because nobody reads them before they are sent.

Tandem tells you every change as soon as you come back to its window. The page **Vocabulary** lists them with what was there before, and each can be undone until you keep it, also if Claude has added the word again without a replacement. After 50 changes that you have neither kept nor undone, Claude has to wait. A replacement stays marked as one by Claude also after that. It becomes yours when you save it yourself with the pencil.

If you switch the vocabulary off, this switch goes off too. The replacements stay as they are.

## How it works

`meetily --mcp <data directory>` runs a [Model Context Protocol](https://modelcontextprotocol.io) server on stdin and stdout instead of the app. `tandem mcp` of the [command line](DICTATION.md#command-line) does the same. The database is opened for every request with `PRAGMA query_only`, which makes SQLite refuse changes. The vocabulary is a file of its own. The switches are in `claude-access.json` in the data folder and are read before every answer. If this file is damaged, Claude gets nothing until you switch it on again. Changes of replacements wait for you in `dictation-vocabulary-changes.json` there. They are written into this list before they count. **Add to Claude** creates `Tandem.mcpb` in the application data directory; it holds only a launcher for this command. Inside it is still called `meetily`, because Claude would take [another name](https://support.claude.com/en/articles/12592343) for another extension. If the user has [moved the data](MEETINGS.md#folder-with-all-data), the path stays the same. If the data is not there, every answer says why.

| Part | Location |
| --- | --- |
| Tools and answers | [server.rs](../frontend/src-tauri/src/claude/server.rs) |
| Search | [search.rs](../frontend/src-tauri/src/claude/search.rs) |
| Reading meetings and tasks | [meetings.rs](../frontend/src-tauri/src/claude/meetings.rs) |
| Reading dictations, changing the vocabulary | [dictation/cli.rs](../frontend/src-tauri/src/dictation/cli.rs) |
| Replacements by Claude | [dictation/by_claude.rs](../frontend/src-tauri/src/dictation/by_claude.rs), [ClaudeChanges.tsx](../frontend/src/components/Dictation/ClaudeChanges.tsx) |
| Switches | [access.rs](../frontend/src-tauri/src/claude/access.rs) |
| Connections that lead nowhere | [connection.rs](../frontend/src-tauri/src/claude/connection.rs) |
| Claude Desktop extension | [extension.rs](../frontend/src-tauri/src/claude/extension.rs) |
| Settings | [ClaudeSettings.tsx](../frontend/src/components/ClaudeSettings.tsx) |
