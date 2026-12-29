#!/bin/sh

# @raycast.schemaVersion 1
# @raycast.title Show Dictation Modes
# @raycast.mode fullOutput
# @raycast.packageName Tandem
# @raycast.description The names of the modes. The active one has a star

tandem="$HOME/.local/bin/tandem"
if [ ! -x "$tandem" ]; then
  echo "Switch on the command “tandem” in Tandem: Settings > Other"
  exit 1
fi
exec "$tandem" modes
