#!/bin/sh

# @raycast.schemaVersion 1
# @raycast.title Show Last Dictation
# @raycast.mode fullOutput
# @raycast.packageName Meetily
# @raycast.description The text of the last dictation

meetily="$HOME/.local/bin/meetily"
if [ ! -x "$meetily" ]; then
  echo "Switch on the command “meetily” in Meetily: Settings > General"
  exit 1
fi
exec "$meetily" last
