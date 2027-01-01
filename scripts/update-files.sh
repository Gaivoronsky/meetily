#!/bin/bash
# Makes the files for updates out of the disk image of a release: the app as an archive, its signature, and latest.json,
# which the installed apps ask for. Publishes nothing, and prints nothing of the key.
# This is not a part of release-macos.sh: a build runs the code of many others, and none of it may see the key or its password.
# usage: TAURI_SIGNING_PRIVATE_KEY_PATH=<file> scripts/update-files.sh <folder with the disk image> <file with the notes> <SHA-256>
# The last one is what release-macos.sh has printed for the disk image: what was built is signed, and nothing else.
# You are asked for the password of the key, unless TAURI_SIGNING_PRIVATE_KEY_PASSWORD has it.
set -euo pipefail

# Before any other program runs: only the one that signs gets them
key=${TAURI_SIGNING_PRIVATE_KEY_PATH:-} password=${TAURI_SIGNING_PRIVATE_KEY_PASSWORD-} has_password=${TAURI_SIGNING_PRIVATE_KEY_PASSWORD+yes}
unset TAURI_SIGNING_PRIVATE_KEY TAURI_SIGNING_PRIVATE_KEY_PATH TAURI_SIGNING_PRIVATE_KEY_PASSWORD

fail() { echo "NOT GOOD FOR AN UPDATE: $1" >&2; exit 1; }
[ $# = 3 ] || fail "the folder with the disk image, the notes, and the SHA-256 of the disk image are needed"
[ -f "$key" ] || fail "there is no key at TAURI_SIGNING_PRIVATE_KEY_PATH"
key=$(cd "$(dirname "$key")" && pwd)/$(basename "$key")
[ -s "$2" ] || fail "the notes are missing: what is new"
folder=$(cd "$1" && pwd) notes=$(cd "$(dirname "$2")" && pwd)/$(basename "$2")
images=("$folder"/Tandem_*_aarch64.dmg)
[ ${#images[@]} = 1 ] && [ -f "${images[0]}" ] || fail "there has to be one disk image in the folder"
repository=$(cd "$(dirname "$0")/.." && pwd)
place=$(mktemp -d)
trap 'hdiutil detach -quiet "$place/image" 2> /dev/null || true; rm -rf "$place"' EXIT
mkdir "$place/files" "$place/archive" "$place/image"

# A copy that nobody else changes between the check and the signature
cp "${images[0]}" "$place/image.dmg"
[ "$(shasum -a 256 "$place/image.dmg" | cut -d ' ' -f 1)" = "$3" ] || fail "the disk image is not the one with this SHA-256"
# The app that people get with the disk image, and no other
hdiutil attach -quiet -readonly -nobrowse -noautoopen -mountpoint "$place/image" "$place/image.dmg" || fail "the disk image does not open"
app=$place/image/Tandem.app
codesign --verify --deep --strict "$app" || fail "the app in the disk image is damaged"
about() { plutil -extract "$1" raw "$app/Contents/Info.plist"; }
of_source() { node -p 'process.argv[2].split(".").reduce((value, name) => value[name], JSON.parse(fs.readFileSync(process.argv[1])))' "$repository/frontend/src-tauri/tauri.conf.json" "$1"; }
# The installed apps would refuse another one
[ "$(about CFBundleIdentifier)" = "$(of_source identifier)" ] || fail "it is another app"
grep -qaF "$(of_source plugins.updater.pubkey)" "$app/Contents/MacOS/meetily" || fail "the app was built with another public key, and could not take the next update"
# Only release-macos.sh writes it into the app. Whoever took another one would never hear of an update again
grep -qaF https://github.com/Gaivoronsky/tandem/releases/latest/download/latest.json "$app/Contents/MacOS/meetily" || fail "the app does not know where to look for updates: it is not from release-macos.sh"
version=$(about CFBundleShortVersionString)
[ "$(basename "${images[0]}")" = "Tandem_${version}_aarch64.dmg" ] || fail "the disk image has the name of another version"
archive=$place/files/Tandem_${version}_aarch64.app.tar.gz

# Without the name of the user of this computer, and without files for what only macOS knows about a file
COPYFILE_DISABLE=1 tar --uid 0 --gid 0 --uname "" --gname "" -czf "$archive" -C "$place/image" Tandem.app
tar -xzf "$archive" -C "$place/archive"
codesign --verify --deep --strict "$place/archive/Tandem.app" || fail "the app in the archive is damaged"
diff -r "$place/archive/Tandem.app" "$app" > /dev/null || fail "the archive and the disk image have different apps"

# The program that signs comes anew from npm, and has to have the checksums of the last commit. The one in the folder of the
# source code, and what pnpm keeps for later, were there while others were building.
for name in cli cli-darwin-arm64; do
    read -r number checksum < <(git -C "$repository" show HEAD:frontend/pnpm-lock.yaml | node -e '
        const found = fs.readFileSync(0, "utf8").match(new RegExp(`@tauri-apps/${process.argv[1]}@([0-9.]+).:\\n +resolution: [{]integrity: sha512-([^}]+)`));
        if (found) console.log(found[1], found[2]);
    ' "$name") || fail "the lockfile has no $name"
    curl -fsSL -o "$place/$name.tgz" "https://registry.npmjs.org/@tauri-apps/$name/-/$name-$number.tgz" || fail "the program that signs was not downloaded"
    [ "$(openssl dgst -sha512 -binary "$place/$name.tgz" | base64)" = "$checksum" ] || fail "$name from npm is not the one of the lockfile"
    mkdir -p "$place/signer/node_modules/@tauri-apps/$name"
    tar -xzf "$place/$name.tgz" -C "$place/signer/node_modules/@tauri-apps/$name" --strip-components 1
done

[ -n "$has_password" ] || { read -rsp "Password of the key: " password; echo; }
library=$place/signer/node_modules/@tauri-apps/cli-darwin-arm64/cli.darwin-arm64.node
[ -f "$library" ] || fail "the program that signs is not whole"
# Only with what was checked, whatever the shell has set for Node. The password must not be in a command: others can see those
(cd "$place/signer" && unset NODE_OPTIONS NODE_PATH && NAPI_RS_NATIVE_LIBRARY_PATH=$library TAURI_SIGNING_PRIVATE_KEY_PATH=$key TAURI_SIGNING_PRIVATE_KEY_PASSWORD=$password \
    node node_modules/@tauri-apps/cli/tauri.js signer sign "$archive" > /dev/null) || fail "it was not signed"
node "$repository/scripts/latest-json.mjs" "$archive" "$version" "$notes" > "$place/files/latest.json" || fail "the signature is not the right one"

cp "$place/files/"* "$folder/"
echo "Put these into the release v$version, beside the disk image:"
(cd "$place/files" && ls)
