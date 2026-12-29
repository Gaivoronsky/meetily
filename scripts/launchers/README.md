# Meetily in Raycast, Alfred and Shortcuts

macOS only. Everything here calls the command `meetily`, so switch it on first: **Settings > General > The command “meetily”**. To start dictations, to change the mode and to write a dictation again, the command opens links such as `meetily://record`. The first one brings Meetily to the front with the question whether links may do that. If you do not allow it, the command says so from then on, and **Settings > Dictation > Let links control dictation** changes it.

What you type goes to `meetily` as one argument in quotes, so a shell never reads it as a command. Keep it so in your own ones.

## Raycast

In Raycast, open **Settings > Extensions > Script Commands**, choose **Add Directories** and take a copy of the folder [raycast](raycast/). Each command can get its own shortcut there.

| Command | What it does | Calls |
| --- | --- | --- |
| Dictate | Starts a dictation, or ends it and inserts the text | `meetily record` |
| Choose Dictation Mode | Makes a mode active. The beginning of its name is enough | `meetily mode <name>` |
| Show Dictation Modes | The names of the modes | `meetily modes` |
| Show Last Dictation | Its text, which can be copied there | `meetily last` |
| Search Dictations | Dictations with these words | `meetily search <words>` |
| Write Last Dictation Again | The same sound in another mode, or in the active one. The new text replaces the old one | `meetily again 1 <mode>` |
| Open Meetily Settings | Opens the settings | `meetily settings` |

`meetily help` lists what else there is. For another command, copy one of the files and change its title and its last line.

## Alfred

Workflows need the Powerpack. In all scripts choose `/bin/zsh` and **with input as argv**. Do not use `{query}`: Alfred puts it into the script itself, and the shell could run a part of it. The folder [alfred](alfred/) has two scripts that make lists; take a copy of it.

| To | Begin with | Connect it with |
| --- | --- | --- |
| Dictate | **Hotkey** | **Run Script**: `"$HOME/.local/bin/meetily" record` |
| Choose a mode from a list | **Script Filter**: `"/path/to/alfred/meetily-modes.sh"`. **Alfred filters results** narrows it while you type | **Run Script**: `"$HOME/.local/bin/meetily" mode "$1"` |
| Find a dictation | **Script Filter**, **Argument Optional**: `"/path/to/alfred/meetily-search.sh" "$1"` | **Copy to Clipboard**. It gets the whole text |
| Write the found one again, in place of its text | The same, with a modifier key at the connection | **Run Script**: `"$HOME/.local/bin/meetily" again "$id"` |

For another list, `meetily modes --json` and `meetily search <words> --json` give the same in JSON.

## Shortcuts

Allow **Allow Running Scripts** in the settings of Shortcuts, under **Advanced**. Then add the action **Run Shell Script** with this text:

```
"$HOME/.local/bin/meetily" record
```

For a mode or a search, put **Ask for Input** before it, choose **as arguments** for **Pass Input**, and write `"$HOME/.local/bin/meetily" search "$1"`.
