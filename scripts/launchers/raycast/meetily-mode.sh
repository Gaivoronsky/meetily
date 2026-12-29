#!/bin/sh

# @raycast.schemaVersion 1
# @raycast.title Choose Dictation Mode
# @raycast.mode compact
# @raycast.packageName Meetily
# @raycast.description Makes a mode active by the beginning of its name
# @raycast.argument1 { "type": "text", "placeholder": "Mode, or how it begins" }

meetily="$HOME/.local/bin/meetily"
if [ ! -x "$meetily" ]; then
  echo "Switch on the command “meetily” in Meetily: Settings > General"
  exit 1
fi
exec "$meetily" mode "$1"
