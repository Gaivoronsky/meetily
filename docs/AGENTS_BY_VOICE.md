# Answering coding agents by voice

macOS only. Settings > Claude > Answer coding agents by voice.

When Claude Code, Codex or Cursor finishes, asks a question or needs a permission while you are in another program, a card appears at the upper right corner of the screen. Press ⌥⇧Space or the microphone on the card and speak, type, or click an answer. It goes back into the same session.

| The agent | The card | The answer |
| --- | --- | --- |
| has finished | shows the last message | is the next message of the user |
| wants to use a tool | shows everything that the tool would do | Deny, Allow once, Allow this session. Words deny it and tell Claude why, they never allow |
| asks with choices | shows the choices | one or more choices, or other words |

| | Claude Code | Codex | Cursor |
| --- | --- | --- | --- |
| has finished | yes | yes | yes, without its last message |
| needs a permission | yes | yes, only once | no |
| asks with choices | yes | no | no |

Codex runs new hooks only after you have trusted them there with `/hooks`. Codex and Cursor are built after their documentation and source, and were not tried with the real programs yet.

## Rules

- The card does not appear while the window of the session is in front. It goes when you return there, and the agent asks there as usual.
- Closing the card decides nothing.
- A click counts only for the request that was there when the mouse went down, and only after 0.8 seconds. Allowing needs the end of the text to have been on the screen. Characters that hide something are written out.
- “Allow this session” names what else it allows. Other modes and rules that cannot be named are never allowed from here.
- A language model may rewrite the spoken answer, but it gets nothing from the clipboard or the screen for it.
- “Has finished” goes after five minutes. The session stands still while a card is open.
- In tmux, screen and over SSH there is no card, because nobody can tell when you look at the session.
- `claude -p`, `codex exec`, `cursor-agent -p` and the helpers of Claude do not show it.
- While helpers of Claude still work in the background, it has not finished.
- A spoken answer belongs to the question that was on the card when you began. If you click an answer meanwhile, what you said is copied and does not answer the next question.
- The dictation shortcut always writes into the program in front. Only the shortcut of the card answers the agent, and it belongs to the other programs while there is no card.
- Without Meetily the hooks end at once.

## How it works

Each switch adds hooks to one file. Each hook runs `meetily --agent-hook <data folder> <agent>`, and is silent if the app is gone.

| Agent | File | Hooks |
| --- | --- | --- |
| Claude Code | `~/.claude/settings.json`, or in `CLAUDE_CONFIG_DIR` | `Stop`, `PermissionRequest`, `PreToolUse` for `AskUserQuestion` |
| Codex | `~/.codex/hooks.json`, or in `CODEX_HOME` | `Stop`, `PermissionRequest` |
| Cursor | `~/.cursor/hooks.json`, or in `CURSOR_CONFIG_DIR` | `stop` |

 The rest of the file stays as it is, and a file that is not valid JSON is not touched.

The hook reads the input of the agent ([Claude Code](https://code.claude.com/docs/en/hooks), [Codex](https://github.com/openai/codex/blob/main/codex-rs/hooks/src/schema.rs)), sends it to the app through a socket in the private folder for temporary files, waits for at most 29 minutes and prints the answer. It believes only an app that runs from the same place as the hook. Nothing is stored except the dictation itself, which is in the history.

If the app was moved, switch it off and on again: the hooks contain its place.

| Part | Where |
| --- | --- |
| Hook | [hook.rs](../frontend/src-tauri/src/agents/hook.rs), [request.rs](../frontend/src-tauri/src/agents/request.rs) |
| Settings of the agents | [install.rs](../frontend/src-tauri/src/agents/install.rs) |
| Requests that wait | [desk.rs](../frontend/src-tauri/src/agents/desk.rs) |
| Card | [AgentCard.swift](../frontend/src-tauri/recording-window/AgentCard.swift) |
