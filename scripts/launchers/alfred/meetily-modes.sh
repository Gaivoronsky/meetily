#!/bin/sh
# For a Script Filter of Alfred: the modes of dictation as a list. What is chosen is the ID, for: meetily mode "$1"

meetily="$HOME/.local/bin/meetily"
if [ ! -x "$meetily" ]; then
  echo '{"items":[{"title":"Switch on the command “meetily” in Meetily: Settings > General","valid":false}]}'
  exit
fi
modes=$("$meetily" modes --json) || exit 1
exec /usr/bin/osascript -l JavaScript -e 'function run([modes]) {
  const items = JSON.parse(modes).map(({ id, name, active }) => ({ title: name, subtitle: active ? "Active" : "", arg: id, autocomplete: name }))
  return JSON.stringify({ items })
}' "$modes"
