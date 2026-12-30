#!/bin/bash
# Builds the FFmpeg that goes into Tandem on a Mac with Apple silicon: only FFmpeg's own code, no other libraries. So its
# source code is one archive, and it is under the LGPL. Tandem needs it for sound only: AAC, and reading what people import.
# usage: scripts/ffmpeg/build-macos.sh <folder for the result>
set -euo pipefail

VERSION=8.0.1
SHA256=05ee0b03119b45c0bdb4df654b96802e909e0a752f72e4fe3794f487229e5a41
SOURCE="https://github.com/Gaivoronsky/tandem/releases/download/ffmpeg-1/ffmpeg-$VERSION.tar.xz"

mkdir -p "${1:?The folder for the result is missing}"
result=$(cd "$1" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"

curl -fsSL --retry 3 -o ffmpeg.tar.xz "$SOURCE"
echo "$SHA256  ffmpeg.tar.xz" | shasum -a 256 -c -
tar -xJf ffmpeg.tar.xz
cd "ffmpeg-$VERSION"

# As old as the oldest macOS that Tandem runs on, see bundle.macOS in tauri.conf.json
export MACOSX_DEPLOYMENT_TARGET=14.2
./configure --arch=arm64 --cc=clang --disable-autodetect --enable-zlib --disable-network \
  --disable-doc --disable-debug --disable-ffplay --disable-ffprobe
make -j"$(sysctl -n hw.ncpu)" ffmpeg
strip ffmpeg

[[ "$(./ffmpeg -hide_banner -L)" == *"GNU Lesser General Public"* ]] || { echo "This build is not under the LGPL"; exit 1; }
mkdir "$work/archive"
cp ffmpeg COPYING.LGPLv2.1 "$work/archive/"
rm -f "$result/ffmpeg-$VERSION-macos-arm64.zip"
(cd "$work/archive" && zip -qX "$result/ffmpeg-$VERSION-macos-arm64.zip" ffmpeg COPYING.LGPLv2.1)
shasum -a 256 "$result/ffmpeg-$VERSION-macos-arm64.zip"
