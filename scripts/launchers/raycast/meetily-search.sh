#!/bin/sh

# @raycast.schemaVersion 1
# @raycast.title Search Dictations
# @raycast.mode fullOutput
# @raycast.packageName Meetily
# @raycast.description Dictations with these words, newest first
# @raycast.argument1 { "type": "text", "placeholder": "Words" }

meetily="$HOME/.local/bin/meetily"
if [ ! -x "$meetily" ]; then
  echo "Switch on the command “meetily” in Meetily: Settings > General"
  exit 1
fi
exec "$meetily" search "$1"
