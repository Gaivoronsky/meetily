#!/bin/sh

# @raycast.schemaVersion 1
# @raycast.title Open Tandem Settings
# @raycast.mode silent
# @raycast.packageName Tandem
# @raycast.description Opens the settings of Tandem

tandem="$HOME/.local/bin/tandem"
if [ ! -x "$tandem" ]; then
  echo "Switch on the command “tandem” in Tandem: Settings > Other"
  exit 1
fi
exec "$tandem" settings
