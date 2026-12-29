# Meetily in Raycast, Alfred and Shortcuts

macOS only. Everything here calls the command `meetily`, so switch it on first: **Settings > General > The command “meetily”**. To start dictations and to change the mode, also switch on **Settings > Dictation > Let links control dictation**. Until then Meetily opens that setting instead.

What you type goes to `meetily` as one argument in quotes, so a shell never reads it as a command. Keep it so in your own ones.

## Raycast

In Raycast, open **Settings > Extensions > Script Commands**, choose **Add Directories** and take a copy of the folder [raycast](raycast/). Each command can get its own shortcut there.

| Command | What it does | Calls |
| --- | --- | --- |
| Dictate | Starts a dictation, or ends it and inserts the text | `meetily record` |
| Choose Dictation Mode | Makes a mode active by its name | `meetily mode <name>` |
| Show Dictation Modes | The names of the modes | `meetily modes` |
| Show Last Dictation | Its text, which can be copied there | `meetily last` |
| Search Dictations | Dictations with these words | `meetily search <words>` |
| Open Meetily Settings | Opens the settings | `meetily settings` |

`meetily help` lists what else there is. For another command, copy one of the files and change its title and its last line.

## Alfred

Workflows need the Powerpack. Make a workflow with a **Keyword** and connect it with **Run Script**. Choose `/bin/zsh` and **with input as argv**, and write:

```
"$HOME/.local/bin/meetily" mode "$1"
```

For a dictation, write `"$HOME/.local/bin/meetily" record` and use a **Hotkey** instead of the keyword. Do not use `{query}`: Alfred puts it into the script itself, and the shell could run a part of it.

## Shortcuts

Allow **Allow Running Scripts** in the settings of Shortcuts, under **Advanced**. Then add the action **Run Shell Script** with this text:

```
"$HOME/.local/bin/meetily" record
```

For a mode or a search, put **Ask for Input** before it, choose **as arguments** for **Pass Input**, and write `"$HOME/.local/bin/meetily" search "$1"`.
