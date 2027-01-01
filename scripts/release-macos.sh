#!/bin/bash
# Makes the disk image for a release, on a Mac with Apple silicon: from the last commit, in a folder of its own, so that
# nothing of this computer gets into it. Publishes nothing.
# usage: scripts/release-macos.sh <folder for the result>
set -euo pipefail

[ "$(uname -sm)" = "Darwin arm64" ] || { echo "This needs a Mac with Apple silicon"; exit 1; }
mkdir -p "${1:?The folder for the result is missing}"
result=$(cd "$1" && pwd)
# The build runs the code of many others. Whatever the shell knows about the key for updates, they do not learn it
unset TAURI_SIGNING_PRIVATE_KEY TAURI_SIGNING_PRIVATE_KEY_PATH TAURI_SIGNING_PRIVATE_KEY_PASSWORD
repository=$(cd "$(dirname "$0")/.." && pwd)
# The folders of the sources are in the finished program, in the texts of errors. This one tells nothing about its owner.
place=/private/tmp/tandem-release
# In one step, so that nobody else can put something there before
mkdir -m 700 "$place" || { echo "Delete $place if no other build uses it"; exit 1; }
trap 'rm -rf "$place"' EXIT
mkdir "$place/cargo"

git clone --quiet "$repository" "$place/tandem"
cd "$place/tandem"
echo "Building $(git log -1 --format='%h %s')"
# Only an app that is made here knows where to ask for updates. An app that somebody builds himself asks nobody
config=frontend/src-tauri/tauri.conf.json
address=https://github.com/Gaivoronsky/tandem/releases/latest/download/latest.json
! grep -q PUBLIC_KEY_OF_TANDEM "$config" || { echo "There is no public key for updates in $config, see docs/BUILDING.md"; exit 1; }
node -e '
    const [file, address] = process.argv.slice(1);
    const config = JSON.parse(fs.readFileSync(file));
    config.plugins.updater.endpoints = [address];
    fs.writeFileSync(file, JSON.stringify(config, null, 4));
' "$config" "$address"
# Only what was downloaded before, which saves time
cargo_home=${CARGO_HOME:-$HOME/.cargo}
for folder in registry git; do [ ! -d "$cargo_home/$folder" ] || cp -cR "$cargo_home/$folder" "$place/cargo/"; done
# Signed ad hoc, whatever certificates and accounts the shell knows
unset APPLE_SIGNING_IDENTITY APPLE_CERTIFICATE APPLE_ID APPLE_PASSWORD APPLE_TEAM_ID APPLE_API_KEY APPLE_API_ISSUER
# With CI the disk image is made without the Finder
export CARGO_HOME="$place/cargo" CI=true
unset CARGO_TARGET_DIR RUSTFLAGS

cd frontend
pnpm install --frozen-lockfile
node ../scripts/third-party-licenses.mjs aarch64-apple-darwin src-tauri/licenses/third-party.txt
./build-gpu.sh
cd ..

app=target/release/bundle/macos/Tandem.app
image=$(echo target/release/bundle/dmg/Tandem_*_aarch64.dmg)
fail() { echo "NOT GOOD FOR A RELEASE: $1"; exit 1; }
# Not with a pipe into `grep -q`: that one stops reading early, and pipefail takes it for a failure
has() { [[ "$1" == *"$2"* ]]; }
codesign --verify --deep --strict "$app" || fail "the signature is broken"
has "$(codesign -dv "$app" 2>&1)" "Signature=adhoc" || fail "it is signed with a certificate"
for text in MIT GPL-3.0 LGPL-2.1 third-party; do [ -s "$app/Contents/Resources/licenses/$text.txt" ] || fail "the license $text is missing"; done
! grep -rlaF "$HOME" "$app" || fail "it has the folder of the user of this computer in it"
has "$("$app/Contents/MacOS/ffmpeg" -hide_banner -L)" "GNU Lesser General Public" || fail "it has another FFmpeg"
hdiutil verify -quiet "$image" || fail "the disk image is broken"
public=$(node -p 'JSON.parse(fs.readFileSync(process.argv[1])).plugins.updater.pubkey' "$config")
for text in "$address" "$public"; do grep -qaF "$text" "$app/Contents/MacOS/meetily" || fail "the app does not know where to look for updates"; done

cp "$image" "$result/"
(cd "$result" && shasum -a 256 "$(basename "$image")")
echo "The installed apps learn about it only with the files of scripts/update-files.sh, see docs/BUILDING.md"
