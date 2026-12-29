#!/bin/sh
# For a Script Filter of Alfred: dictations with the typed words, or the last ones without any. What is chosen is the text,
# and the variable "id" has the dictation, for: meetily again "$id"

meetily="$HOME/.local/bin/meetily"
if [ ! -x "$meetily" ]; then
  echo '{"items":[{"title":"Switch on the command “meetily” in Meetily: Settings > General","valid":false}]}'
  exit
fi
found=$("$meetily" search "$1" --json) || exit 1
# Not as an argument: long dictations are more than macOS takes there
printf '%s' "$found" | /usr/bin/osascript -l JavaScript -e 'function run() {
  const input = $.NSFileHandle.fileHandleWithStandardInput.readDataToEndOfFile
  const found = $.NSString.alloc.initWithDataEncoding(input, $.NSUTF8StringEncoding).js
  const written = JSON.parse(found).map((dictation) => ({ ...dictation, text: dictation.result ?? dictation.raw_text })).filter(({ text }) => text.trim())
  const items = written.slice(0, 40).map(({ id, created_at, app_name, mode_name, text }) => {
    const time = new Date(created_at).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" })
    return { title: text.replace(/\s+/g, " ").slice(0, 200), subtitle: [time, app_name, mode_name].filter(Boolean).join(", "), arg: text, variables: { id } }
  })
  return JSON.stringify({ items: items.length ? items : [{ title: "Nothing found", valid: false }] })
}'
