#!/bin/sh

# @raycast.schemaVersion 1
# @raycast.title Dictate
# @raycast.mode silent
# @raycast.packageName Meetily
# @raycast.description Starts a dictation, or ends it and inserts the text

meetily="$HOME/.local/bin/meetily"
if [ ! -x "$meetily" ]; then
  echo "Switch on the command “meetily” in Meetily: Settings > General"
  exit 1
fi
exec "$meetily" record
