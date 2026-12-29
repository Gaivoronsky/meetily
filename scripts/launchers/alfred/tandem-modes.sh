#!/bin/sh
# For a Script Filter of Alfred: the modes of dictation as a list. What is chosen is the ID, for: tandem mode "$1"

tandem="$HOME/.local/bin/tandem"
if [ ! -x "$tandem" ]; then
  echo '{"items":[{"title":"Switch on the command “tandem” in Tandem: Settings > Other","valid":false}]}'
  exit
fi
modes=$("$tandem" modes --json) || exit 1
exec /usr/bin/osascript -l JavaScript -e 'function run([modes]) {
  const items = JSON.parse(modes).map(({ id, name, active }) => ({ title: name, subtitle: active ? "Active" : "", arg: id, autocomplete: name }))
  return JSON.stringify({ items })
}' "$modes"
