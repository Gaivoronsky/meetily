#!/bin/sh

# @raycast.schemaVersion 1
# @raycast.title Show Dictation Modes
# @raycast.mode fullOutput
# @raycast.packageName Meetily
# @raycast.description The names of the modes. The active one has a star

meetily="$HOME/.local/bin/meetily"
if [ ! -x "$meetily" ]; then
  echo "Switch on the command “meetily” in Meetily: Settings > General"
  exit 1
fi
exec "$meetily" modes
