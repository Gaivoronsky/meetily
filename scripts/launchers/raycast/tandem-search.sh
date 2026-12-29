#!/bin/sh

# @raycast.schemaVersion 1
# @raycast.title Search Dictations
# @raycast.mode fullOutput
# @raycast.packageName Tandem
# @raycast.description Dictations with these words, newest first
# @raycast.argument1 { "type": "text", "placeholder": "Words" }

tandem="$HOME/.local/bin/tandem"
if [ ! -x "$tandem" ]; then
  echo "Switch on the command “tandem” in Tandem: Settings > Other"
  exit 1
fi
exec "$tandem" search "$1"
