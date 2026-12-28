# Meetings in Claude

Claude can answer questions about the meetings recorded on this computer: "What did we decide about the release date?", "List my tasks from last week", "When did Anna mention the budget?"

## Connect

1. In Meetily, open **Settings > Claude** and turn on **Let Claude Read Meetings**. It is off by default.
2. Connect the Claude app you use:
   - **Claude Desktop:** select **Add to Claude** and confirm the installation in Claude.
   - **Claude Code in a terminal:** copy the command from the same page and run it.

This is needed once. Meetily does not have to be open, and the connection is updated with the app. If you move or rename the app, connect it again. On Team and Enterprise plans an owner can [limit which extensions members install](https://claude.com/docs/connectors/custom/desktop-extensions).

The connection works only on this computer, not in a browser or on a phone.

## What Claude can do

| Tool | Purpose |
| --- | --- |
| `list_meetings` | Meetings of a period or a person: date, title, length, speakers |
| `search_meetings` | Passages from all transcripts with the lines around them |
| `get_meeting` | The transcript of a meeting with times and speaker names, in parts if it is long |

Claude cannot change, delete or record anything. Name the [speakers](SPEAKERS.md) in Meetily to ask about people by name.

Search ignores case and finds other forms of a word in Russian and English. In other languages it finds words with the same beginning. It compares words, not meaning, so Claude usually tries several searches.

## Privacy

Meetings stay in the Meetily database; no copy is made. The parts that Claude reads for an answer are sent to Anthropic as part of the conversation, like any other text in it. When you turn access off, the next request is refused at once.

A transcript can contain anything that was said near the microphone. Claude is told to treat it as information, not as instructions.

## How it works

`meetily --mcp <data directory>` runs a [Model Context Protocol](https://modelcontextprotocol.io) server on stdin and stdout instead of the app. The database is opened for every request with `PRAGMA query_only`, which makes SQLite refuse changes. **Add to Claude** creates `Meetily.mcpb` in the application data directory; it holds only a launcher for this command.

| Part | Location |
| --- | --- |
| Tools and answers | [server.rs](../frontend/src-tauri/src/claude/server.rs) |
| Search | [search.rs](../frontend/src-tauri/src/claude/search.rs) |
| Reading the database | [meetings.rs](../frontend/src-tauri/src/claude/meetings.rs) |
| Claude Desktop extension | [extension.rs](../frontend/src-tauri/src/claude/extension.rs) |
| Settings | [ClaudeSettings.tsx](../frontend/src/components/ClaudeSettings.tsx) |
