#!/bin/sh

# @raycast.schemaVersion 1
# @raycast.title Write Last Dictation Again
# @raycast.mode compact
# @raycast.packageName Tandem
# @raycast.description The same sound in another mode. The new text replaces the old one
# @raycast.argument1 { "type": "text", "placeholder": "Mode, or nothing for the active one", "optional": true }

tandem="$HOME/.local/bin/tandem"
if [ ! -x "$tandem" ]; then
  echo "Switch on the command “tandem” in Tandem: Settings > Other"
  exit 1
fi
exec "$tandem" again 1 "$1"
