#!/bin/sh

# @raycast.schemaVersion 1
# @raycast.title Open Meetily Settings
# @raycast.mode silent
# @raycast.packageName Meetily
# @raycast.description Opens the settings of Meetily

meetily="$HOME/.local/bin/meetily"
if [ ! -x "$meetily" ]; then
  echo "Switch on the command “meetily” in Meetily: Settings > General"
  exit 1
fi
exec "$meetily" settings
