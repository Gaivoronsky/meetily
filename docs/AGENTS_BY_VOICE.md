# Answering coding agents by voice

macOS only. Settings > Agents > Answer coding agents by voice. The keys for an answer are in Settings > Shortcuts.

When Claude Code, Codex, Cursor, Grok, OpenCode or Pi finishes, asks a question, needs a permission or stops with an error while you are in another program, a card appears at the upper right corner of the screen. Press ⌥⇧Space or the microphone on the card and speak, type, or click an answer. It goes back into the same session.

| The agent | The card | The answer |
| --- | --- | --- |
| has finished | shows the last message | is the next message of the user |
| wants to use a tool | shows everything that the tool would do | Deny, Allow once, Allow this session, and sometimes Always in this project. Words deny it and tell Claude why, they never allow |
| asks with choices | shows the choices | one or more choices, or other words |
| has stopped with an error | shows the error, such as a limit or a failed login | none: the agent takes no answer to it. A button opens the program with the session |
| waits in its own window | says so, with the question if the agent tells it | none, as for an error |

| | Claude Code | Codex | Cursor | Grok | OpenCode | Pi |
| --- | --- | --- | --- | --- | --- | --- |
| has finished | yes | yes | yes | yes | yes | yes |
| needs a permission | yes | yes, only once | no | only told | yes, once or always | it does not ask |
| asks with choices | yes | yes | no | only told | yes | only told, for its extensions |
| has stopped with an error | yes, from version 2.1.78 | no | yes, without the reason | yes | yes | yes |

All but Claude Code are built after their documentation and source, read in December 2026, and were not tried with the real programs yet.

- **Codex** runs new hooks only after you have trusted them there with `/hooks`. A hook cannot answer its questions, only refuse the tool that asks and give a reason. So your answer is that reason, and Codex shows that a hook has blocked the question. A permission also shows why Codex asks, such as the address in the network. Outside plan mode Codex asks only if you have switched on an experiment of its own. It would then go on after two minutes without an answer, but it waits as long as the card is open.
- **Cursor** is called the Agents Window of Grok Build in its newer documentation. It has hooks before every command, but none of them says whether Cursor would ask. A card would then come for commands that it runs by itself, so there is none for permissions.
- **Grok** is the terminal program of xAI, not the one of the same name from others. It lets a hook only refuse a tool, never allow it, and cuts the reason after 256 letters. So the card says that Grok waits, and you answer there. After eight answers in a row it wants the next message in its own window, and it cuts an answer after 10,000 letters. If its sessions share one process (`use_leader` in its settings, off by default), the card may not come, because that process does not belong to a window. `grok --no-leader` starts one without it.
- **OpenCode** needs version 2.0.4 or later and its terminal interface: in earlier ones the answer does not arrive. Its server works in the background, so in the web and desktop interface nobody can tell when you look at the session. A permission for a tool that the card cannot show as a whole is left to its window, without a card. OpenCode takes a refusal for all permissions that the session waits for. “Always” is its own [Allow always](https://opencode.ai/docs/permissions/#approvals).
- **Pi** needs version 0.84.4.
- **DeepSeek Harness** is left out. It is a page in the browser, or in a [program around it](https://github.com/deepseek-ai/deepseek-harness/blob/master/apps/desktop/README.md), so nobody can tell when you look at the session. For permissions it provides for [one place that answers](https://github.com/deepseek-ai/deepseek-harness/blob/master/packages/interaction/user-approval/README.md#composing-answerers), and that is this page. Its [bridge for the hooks of Claude Code](https://github.com/deepseek-ai/deepseek-harness/blob/master/packages/experimental/hooks-claude-code/README.md) is an experiment that does not come with the program. Of what a card needs it tells only that a turn ends, without the last message, and nothing about errors and permissions. And it is a [preview that announces changes which break other programs](https://github.com/deepseek-ai/deepseek-harness#developer-preview).

## Rules

- The card does not appear while the window of the session is in front. It goes when you return there, and the agent asks there as usual.
- Closing the card decides nothing.
- Nothing that an agent does without asking gets a card.
- A click counts only for the request that was there when the mouse went down, and only after 0.8 seconds. Allowing needs the end of the text to have been on the screen. Characters that hide something are written out.
- “Allow this session” names what else it allows. Other modes and rules that cannot be named are never allowed from here.
- “Always in this project” is there only if the agent itself suggests a rule. For Claude Code it has to be one for the project, as it is suggested in the terminal. The card shows the whole rule, and nothing else is added. Claude Code writes it into `.claude/settings.local.json` of the project, where you can delete it. Rules for all projects are never made from here, and there is no button that switches the questions off.
- For OpenCode the same button gives its own answer “always”. OpenCode then saves the patterns that it has proposed for this request, and the card shows all of them: `shell: git push *` allows every command that begins so. `*` stands for anything and `?` for any one sign, and `*` alone is written out as everything with that tool. They hold for later sessions too, and for other copies of the same repository, because these are one project for OpenCode. What waits already and is covered by them goes on as well. A rule of its settings that forbids something still wins. There is no such button if OpenCode proposes nothing, if the patterns are too long or more than twelve, if one cannot be read, or if the folder has no project of its own: up to version 2.4.2 all folders without a repository are one project.
- A language model may rewrite the spoken answer, but it gets nothing from the clipboard or the screen for it. [Replacements that Claude has made](CLAUDE_CONNECTION.md#replacements) are not used in it.
- “Has finished” goes after five minutes. The session stands still while a card is open, only OpenCode and Pi go on when you write there.
- An error, or an agent that waits in its own window, goes when it was on the screen for five minutes, or when the session goes on. Nothing waits for it, and cards that want an answer come before it.
- “...” on the card silences this session until Meetily ends, or its project for good. What waits from there goes on without a decision, and the agent asks in its own window. The settings list the silent projects and let them speak again. A project is the folder where the session was started, without the folders in it.
- In tmux, screen and over SSH there is no card, because nobody can tell when you look at the session.
- `claude -p`, `codex exec`, `cursor-agent -p`, `grok -p`, `opencode run`, `pi -p` and the helpers of an agent do not show it. Only a permission for a helper of OpenCode does.
- While helpers of Claude, Grok or OpenCode still work in the background, it has not finished.
- Cursor also runs the hooks of Claude Code, and Grok those of both. These are silent there. To get cards, switch on the agent itself.
- A spoken answer belongs to the question that was on the card when you began. If you click an answer meanwhile, what you said is copied and does not answer the next question.
- The dictation shortcut always writes into the program in front. Only the shortcut of the card answers the agent, and it belongs to the other programs while there is no card.
- Without Meetily the hooks end at once.

## How it works

Each switch changes one file. Each hook runs `meetily --agent-hook <data folder> <agent>`, and is silent if the app is gone.

| Agent | File | Hooks |
| --- | --- | --- |
| Claude Code | `~/.claude/settings.json`, or in `CLAUDE_CONFIG_DIR` | `Stop`, `StopFailure`, `PermissionRequest`, `PreToolUse` for `AskUserQuestion` |
| Codex | `~/.codex/hooks.json`, or in `CODEX_HOME` | `Stop`, `PermissionRequest`, `PreToolUse` for `request_user_input` |
| Cursor | `~/.cursor/hooks.json`, or in `CURSOR_CONFIG_DIR` | `afterAgentResponse`, which has the last message, and `stop` |
| Grok | `~/.grok/hooks/meetily.json`, or in `GROK_HOME` | `Stop`, `StopFailure`, `Notification` for `permission_prompt`, `PreToolUse` for `ask_user_question` |
| OpenCode | `~/.config/opencode/plugins/meetily/tui.js`, or in `OPENCODE_CONFIG_DIR` | a plugin |
| Pi | `~/.pi/agent/extensions/meetily.js`, or in `PI_CODING_AGENT_DIR` | an extension |

The first three files belong to you. The rest of them stays as it is, and a file that is not valid JSON is not touched. Before the hooks come in, the file is copied to the same place with `.before-meetily` at the end of its name. The copy stays when you switch the agent off, and is replaced when you switch it on again.

The last three belong to Meetily, and go when you switch the agent off. The [plugin](../frontend/src-tauri/src/agents/plugins/opencode.js) and the [extension](../frontend/src-tauri/src/agents/plugins/pi.js) run the hook as Claude Code would, and send its answer to the session. Another file in their place is not replaced.

If a new version of Meetily has more hooks, the old ones go on, and the settings offer to add the others. Nothing is changed without that click, and no other hook moves by it. That matters for Codex, which trusts a hook by its place in the list: if you switch Codex off, your own hooks behind those of Meetily move up, and you have to trust them there again. A Claude Code that is too old gets no `StopFailure`, because it could refuse the whole file.

The hook reads the input of the agent ([Claude Code](https://code.claude.com/docs/en/hooks), [Codex](https://developers.openai.com/codex/hooks) and its [source](https://github.com/openai/codex/blob/main/codex-rs/hooks/src/schema.rs), [Cursor](https://docs.grok.com/build/agents-window/hooks), [Grok](https://docs.grok.com/build/features/hooks) and its [longer guide](https://github.com/xai-org/grok-build/blob/main/crates/codegen/xai-grok-pager/docs/user-guide/10-hooks.md), [OpenCode](https://opencode.ai/docs/build/plugins/cli/), [Pi](https://pi.dev/docs/latest/extensions)), sends it to the app through a socket in the private folder for temporary files, waits for at most 29 minutes and prints the answer. It believes only an app that runs from the same place as the hook. Nothing is stored except the dictation itself, which is in the history, and the silent projects, which are in `agents.json` in the data folder. The last message of a Cursor session stays in memory until its card comes, or until the session ends another turn.

If the app was moved, switch it off and on again: the hooks contain its place.

| Part | Where |
| --- | --- |
| Hook | [hook.rs](../frontend/src-tauri/src/agents/hook.rs), [request.rs](../frontend/src-tauri/src/agents/request.rs) |
| Settings of the agents | [install.rs](../frontend/src-tauri/src/agents/install.rs) |
| OpenCode and Pi | [plugins/](../frontend/src-tauri/src/agents/plugins/) |
| Requests that wait | [desk.rs](../frontend/src-tauri/src/agents/desk.rs) |
| Silent projects | [silence.rs](../frontend/src-tauri/src/agents/silence.rs) |
| Card | [AgentCard.swift](../frontend/src-tauri/recording-window/AgentCard.swift) |
