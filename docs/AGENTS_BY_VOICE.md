# Answering Claude Code by voice

macOS only. Settings > Claude > Answer Claude Code by voice.

When Claude Code finishes, asks a question or needs a permission while you are in another program, a card appears at the upper right corner of the screen. Press ⌥⇧Space or the microphone on the card and speak, type, or click an answer. It goes back into the same session.

| Claude Code | The card | The answer |
| --- | --- | --- |
| has finished | shows the last message | is the next message of the user |
| wants to use a tool | shows everything that the tool would do | Deny, Allow once, Allow this session. Words deny it and tell Claude why, they never allow |
| asks with choices | shows the choices | one or more choices, or other words |

## Rules

- The card does not appear while the terminal of the session is in front. It goes when you return there, and Claude Code asks in the terminal as usual.
- Closing the card decides nothing.
- A click counts only for the request that was there when the mouse went down, and only after 0.8 seconds. Allowing needs the end of the text to have been on the screen. Characters that hide something are written out.
- “Allow this session” names what else it allows. Other modes and rules that cannot be named are never allowed from here.
- A language model may rewrite the spoken answer, but it gets nothing from the clipboard or the screen for it.
- “Has finished” goes after five minutes. The session stands still while a card is open.
- In tmux, screen and over SSH there is no card, because nobody can tell when you look at the session.
- `claude -p` and the helpers of Claude do not show it.
- The dictation shortcut always writes into the program in front. Only the shortcut of the card answers Claude Code, and it belongs to the other programs while there is no card.
- Without Meetily the hooks end at once.

## How it works

The switch adds three hooks to `~/.claude/settings.json` (or to the folder in `CLAUDE_CONFIG_DIR`): `Stop`, `PermissionRequest`, and `PreToolUse` for `AskUserQuestion`. Each runs `meetily --agent-hook <data folder>`. The rest of the file stays as it is, and a file that is not valid JSON is not touched.

The hook reads the [input of Claude Code](https://code.claude.com/docs/en/hooks), sends it to the app through a socket in the private folder for temporary files, waits for at most 29 minutes and prints the answer. It believes only an app that runs from the same place as the hook. Nothing is stored except the dictation itself, which is in the history.

If the app was moved, switch it off and on again: the hooks contain its place.

| Part | Where |
| --- | --- |
| Hook | [hook.rs](../frontend/src-tauri/src/agents/hook.rs), [request.rs](../frontend/src-tauri/src/agents/request.rs) |
| Settings of Claude Code | [install.rs](../frontend/src-tauri/src/agents/install.rs) |
| Requests that wait | [desk.rs](../frontend/src-tauri/src/agents/desk.rs) |
| Card | [AgentCard.swift](../frontend/src-tauri/recording-window/AgentCard.swift) |
