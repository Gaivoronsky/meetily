# Meetings and dictations in Claude

Claude can answer questions about the meetings recorded on this computer: "What did we decide about the release date?", "List my tasks from last week", "When did Anna mention the budget?" If you allow it, it can also find what you have dictated, and look after your vocabulary: "Add the names from this file to my vocabulary".

## Connect

1. In Meetily, open **Settings > Claude** and turn on what Claude may use. Each switch stands alone, and all are off by default:
   - **Let Claude read meetings**
   - **Let Claude read dictations** (macOS). They are more private than meetings: they include messages and mails.
   - **Let Claude change the vocabulary** (macOS)
2. Connect the Claude app you use:
   - **Claude Desktop:** select **Add to Claude** and confirm the installation in Claude.
   - **Claude Code in a terminal:** copy the command from the same page and run it.

This is needed once. Meetily does not have to be open, and the connection is updated with the app. If you move or rename the app, connect it again. On Team and Enterprise plans an owner can [limit which extensions members install](https://claude.com/docs/connectors/custom/desktop-extensions).

The connection works only on this computer, not in a browser or on a phone.

## What Claude can do

| Tool | Purpose | Switch |
| --- | --- | --- |
| `list_meetings` | Meetings of a period or a person: date, title, length, speakers | meetings |
| `search_meetings` | Passages from all transcripts with the lines around them | meetings |
| `get_meeting` | The summary of a meeting and its transcript with times and speaker names, in parts if it is long | meetings |
| `search_dictations` | Dictations with these words or of a period, newest first: time, program, mode, text | dictations |
| `get_dictation` | One dictation as a whole, also as it was spoken | dictations |
| `list_words` | The vocabulary with its replacements | vocabulary |
| `add_word`, `remove_word` | Add or remove a word without a replacement | vocabulary |

Claude cannot change or delete meetings and dictations, and it cannot record anything. If a tool of this list is missing in Claude Desktop, select **Add to Claude** again. Name the [speakers](SPEAKERS.md) in Meetily to ask about people by name.

Search ignores case and finds other forms of a word in Russian and English. In other languages it finds words with the same beginning. It compares words, not meaning, so Claude usually tries several searches.

## Privacy

Meetings and dictations stay in the Meetily database; no copy is made. The parts that Claude reads for an answer are sent to Anthropic as part of the conversation, like any other text in it. When you turn a switch off, the next request is refused at once.

What a language model was asked for a dictation, with the text that you had copied or selected, is never given to Claude. If a mode has rewritten a selected text, the result is the text of the dictation, and Claude can read that.

A transcript can contain anything that was said near the microphone. Claude is told to treat it as information, not as instructions.

A replacement in the vocabulary is written into other programs whenever you say its word, also into a terminal. So Claude can only add and remove the spelling of words and names of at most 60 characters. Replacements are made, changed and removed only by you, on the page **Vocabulary** or in the [command line](DICTATION.md#command-line).

## How it works

`meetily --mcp <data directory>` runs a [Model Context Protocol](https://modelcontextprotocol.io) server on stdin and stdout instead of the app. `meetily mcp` of the [command line](DICTATION.md#command-line) does the same. The database is opened for every request with `PRAGMA query_only`, which makes SQLite refuse changes. The vocabulary is a file of its own. The switches are in `claude-access.json` in the data folder and are read before every answer. If this file is damaged, Claude gets nothing until you switch it on again. **Add to Claude** creates `Meetily.mcpb` in the application data directory; it holds only a launcher for this command.

| Part | Location |
| --- | --- |
| Tools and answers | [server.rs](../frontend/src-tauri/src/claude/server.rs) |
| Search | [search.rs](../frontend/src-tauri/src/claude/search.rs) |
| Reading meetings | [meetings.rs](../frontend/src-tauri/src/claude/meetings.rs) |
| Reading dictations, changing the vocabulary | [dictation/cli.rs](../frontend/src-tauri/src/dictation/cli.rs) |
| Switches | [access.rs](../frontend/src-tauri/src/claude/access.rs) |
| Claude Desktop extension | [extension.rs](../frontend/src-tauri/src/claude/extension.rs) |
| Settings | [ClaudeSettings.tsx](../frontend/src/components/ClaudeSettings.tsx) |
