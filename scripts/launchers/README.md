# Tandem in Raycast, Alfred and Shortcuts

macOS only. Everything here calls the command `tandem`, so switch it on first: **Settings > Other > The command “tandem”**. To start dictations, to change the mode and to write a dictation again, the command opens links such as `tandem://record`. The first one brings Tandem to the front with the question whether links may do that. If you do not allow it, the command says so from then on, and **Settings > Other > Let links control dictation** changes it.

What you type goes to `tandem` as one argument in quotes, so a shell never reads it as a command. Keep it so in your own ones.

## Raycast

In Raycast, open **Settings > Extensions > Script Commands**, choose **Add Directories** and take a copy of the folder [raycast](raycast/). Each command can get its own shortcut there.

| Command | What it does | Calls |
| --- | --- | --- |
| Dictate | Starts a dictation, or ends it and inserts the text | `tandem record` |
| Choose Dictation Mode | Makes a mode active. The beginning of its name is enough | `tandem mode <name>` |
| Show Dictation Modes | The names of the modes | `tandem modes` |
| Show Last Dictation | Its text, which can be copied there | `tandem last` |
| Search Dictations | Dictations with these words | `tandem search <words>` |
| Write Last Dictation Again | The same sound in another mode, or in the active one. The new text replaces the old one | `tandem again 1 <mode>` |
| Open Tandem Settings | Opens the settings | `tandem settings` |

`tandem help` lists what else there is. For another command, copy one of the files and change its title and its last line.

## Alfred

Workflows need the Powerpack. In all scripts choose `/bin/zsh` and **with input as argv**. Do not use `{query}`: Alfred puts it into the script itself, and the shell could run a part of it. The folder [alfred](alfred/) has two scripts that make lists; take a copy of it.

| To | Begin with | Connect it with |
| --- | --- | --- |
| Dictate | **Hotkey** | **Run Script**: `"$HOME/.local/bin/tandem" record` |
| Choose a mode from a list | **Script Filter**: `"/path/to/alfred/tandem-modes.sh"`. **Alfred filters results** narrows it while you type | **Run Script**: `"$HOME/.local/bin/tandem" mode "$1"` |
| Find a dictation | **Script Filter**, **Argument Optional**: `"/path/to/alfred/tandem-search.sh" "$1"` | **Copy to Clipboard**. It gets the whole text |
| Write the found one again, in place of its text | The same, with a modifier key at the connection | **Run Script**: `"$HOME/.local/bin/tandem" again "$id"` |

For another list, `tandem modes --json` and `tandem search <words> --json` give the same in JSON.

## Shortcuts

Allow **Allow Running Scripts** in the settings of Shortcuts, under **Advanced**. Then add the action **Run Shell Script** with this text:

```
"$HOME/.local/bin/tandem" record
```

For a mode or a search, put **Ask for Input** before it, choose **as arguments** for **Pass Input**, and write `"$HOME/.local/bin/tandem" search "$1"`.
