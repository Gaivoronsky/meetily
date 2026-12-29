#!/bin/sh

# @raycast.schemaVersion 1
# @raycast.title Choose Dictation Mode
# @raycast.mode compact
# @raycast.packageName Tandem
# @raycast.description Makes a mode active by the beginning of its name
# @raycast.argument1 { "type": "text", "placeholder": "Mode, or how it begins" }

tandem="$HOME/.local/bin/tandem"
if [ ! -x "$tandem" ]; then
  echo "Switch on the command “tandem” in Tandem: Settings > Other"
  exit 1
fi
exec "$tandem" mode "$1"
