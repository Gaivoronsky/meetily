#!/bin/sh

# @raycast.schemaVersion 1
# @raycast.title Write Last Dictation Again
# @raycast.mode compact
# @raycast.packageName Meetily
# @raycast.description The same sound in another mode. The new text replaces the old one
# @raycast.argument1 { "type": "text", "placeholder": "Mode, or nothing for the active one", "optional": true }

meetily="$HOME/.local/bin/meetily"
if [ ! -x "$meetily" ]; then
  echo "Switch on the command “meetily” in Meetily: Settings > General"
  exit 1
fi
exec "$meetily" again 1 "$1"
