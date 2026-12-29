#!/bin/sh

# @raycast.schemaVersion 1
# @raycast.title Show Last Dictation
# @raycast.mode fullOutput
# @raycast.packageName Tandem
# @raycast.description The text of the last dictation

tandem="$HOME/.local/bin/tandem"
if [ ! -x "$tandem" ]; then
  echo "Switch on the command “tandem” in Tandem: Settings > Other"
  exit 1
fi
exec "$tandem" last
