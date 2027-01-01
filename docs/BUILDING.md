# Building Tandem from source

For Macs with Apple silicon there is a [download](../README.md#install). For everything else, and to change Tandem, you build it. Development and tests happen on a Mac with Apple silicon. What is written here about Windows comes from the scripts and the workflows. Nobody has tried it with the current state.

## What you need

| Tool | Version | Remarks |
| --- | --- | --- |
| [Rust](https://rustup.rs) | **1.99.1** | From 1.100 on the build fails: Cargo puts the output of build scripts into another folder, and the versions of `tauri-build` and `ort-sys` in `Cargo.lock` do not know that. It can be newer after an update to `tauri-build` 2.7 and `ort` 2.0.0-rc.14 |
| [Node.js](https://nodejs.org) | 20 or later | The workflows of GitHub use 20. If the interface does not build with the newest one, take 22 |
| [pnpm](https://pnpm.io) | 9.15.9 | `npm install -g pnpm@9.15.9` |
| [CMake](https://cmake.org/download/) | a current one | Builds whisper.cpp and llama.cpp |
| A compiler for C++ | | macOS: Xcode. Windows and Linux: see below |

In the folder of the repository, choose the version of Rust once. It counts for this folder only:

```bash
rustup toolchain install 1.99.1
rustup override set 1.99.1
```

Install the packages of the interface from `frontend/`:

```bash
cd frontend
pnpm install --frozen-lockfile
```

`--frozen-lockfile` installs exactly what the lockfile says. If you change dependencies on purpose, update `pnpm-lock.yaml` and commit it.

### What the build downloads

- The packages of JavaScript and Rust. Some of those of Rust come from GitHub.
- ONNX Runtime, which runs Parakeet, Cohere Transcribe and the models that tell speakers apart.
- FFmpeg, from the release `ffmpeg-1` of this repository, with a check of its SHA-256. It is kept in `frontend/src-tauri/binaries/`, and the build starts it once to see whether it works. Delete it there to get a newer one. The one for Macs with Apple silicon is made with [build-macos.sh](../scripts/ffmpeg/build-macos.sh), without the code of other projects.

The folder `target` in the repository can grow to tens of gigabytes.

## macOS

Tandem needs macOS 14.2 or later. These are all steps on a Mac that has none of the tools. The first build takes a while. If you have built Tandem before version 0.6, read about [its identifier](#another-identifier) first. Otherwise the new app does not see your meetings.

1. Install [Xcode](https://developer.apple.com/xcode/) itself, not only its command line tools. Open it once, so that it can finish its installation.
2. Install [Homebrew](https://brew.sh), and do what its installer names as the next steps at its end.
3. Choose Xcode for building. The installer of Homebrew chooses the command line tools, and with them the build fails:

   ```bash
   sudo xcode-select -s /Applications/Xcode.app
   ```

4. Install the tools. Homebrew can ask before it begins:

   ```bash
   brew install cmake node
   ```

   The installer of Rust asks too. Its first choice is the right one:

   ```bash
   npm install -g pnpm@9.15.9
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
   ```

5. Get the source code and build it. Newer versions of Rust than 1.99.1 do not work yet, so the folder of Tandem gets this one:

   ```bash
   . "$HOME/.cargo/env"
   git clone https://github.com/Gaivoronsky/tandem.git
   cd tandem
   rustup toolchain install 1.99.1
   rustup override set 1.99.1
   cd frontend
   pnpm install --frozen-lockfile
   ./build-gpu.sh
   ```

6. Show `Tandem.app` in the Finder, and put it into the folder Applications. It is there even if the disk image, the last step of the build, fails:

   ```bash
   open ../target/release/bundle/macos
   ```

A part of the build uses `xcodebuild`, which the command line tools do not have. `xcode-select -p` shows what is chosen.

`build-gpu.sh` builds the [helper](#the-helper-for-the-built-in-model), puts it into its place and builds the app. Metal is always on. The results are in `target/release/bundle/` of the repository: `macos/Tandem.app`, and a disk image in `dmg/`. The disk image is made with the Finder, so macOS can ask whether the terminal may control it. If only the disk image fails, use the app.

`./dev-gpu.sh` does the same for development: it starts the app, and changes of the code are taken over.

### A release

[release-macos.sh](../scripts/release-macos.sh) makes the disk image for a release from the last commit, in a folder of its own: signed ad hoc, with the licenses of everybody whose work is in it, and without the folders of your computer. It checks the result and publishes nothing.

```bash
scripts/release-macos.sh ~/Desktop
TAURI_SIGNING_PRIVATE_KEY_PATH=<the private key> scripts/update-files.sh ~/Desktop notes.md <SHA-256>
```

[update-files.sh](../scripts/update-files.sh) takes the app out of the disk image and makes the files for the installed apps. `notes.md` says in Markdown what is new, and people read it in the app. The script asks for the password of the [key for updates](#updates). It is a step of its own, because a build runs the code of many others, and none of it may see the key. So it also downloads the program that signs anew, compares it with the lockfile, and wants the SHA-256 that the first script has printed: only that disk image is signed. Without this step the installed apps do not learn about the version. After it there are four files:

| File | Use |
| --- | --- |
| `Tandem_<version>_aarch64.dmg` | The download |
| `Tandem_<version>_aarch64.app.tar.gz` | The same app for an update |
| `Tandem_<version>_aarch64.app.tar.gz.sig` | Its signature, which is also in the next one |
| `latest.json` | The version, the notes, the signature, and where the archive is |

Make a release on GitHub with the tag `v<version>`, put all of them into it under these names, and mark it as the latest one. Mark those with FFmpeg as pre-releases. The README links to the latest, and the installed apps ask for `latest.json` of the latest. If it has none, they say that there is nothing new.

### Signature and permissions

The app gets a signature without a certificate (ad hoc). macOS binds the permissions and the API keys in the keychain to the signature. So after each new build you have to allow the microphone, the system audio and Accessibility again, and macOS asks once for the keychain. If you have a certificate, set `APPLE_SIGNING_IDENTITY` to its name for the build, as the workflows do. Then they stay.

### Another identifier

macOS binds the data folder, the API keys and the permissions to the identifier of an app. That of Tandem is `io.github.gaivoronsky.tandem`, in [tauri.conf.json](../frontend/src-tauri/tauri.conf.json). Before version 0.6 it was `com.meetily.ai`, the one of the original project.

If you have built Tandem before and want to keep everything as it is, build it with the identifier that you had. Run this in `frontend/`, with the [helper](#the-helper-for-the-built-in-model) in its place:

```bash
pnpm tauri build --config '{"identifier":"com.meetily.ai"}'
```

- It works in the same way with any other one, such as `com.example.old`, and with `pnpm tauri dev`. Do it for every new version.
- On Windows the quotes can get lost. Write `{"identifier":"com.meetily.ai"}` into a file there, and give its path after `--config`.
- On Windows and Linux this command builds for the processor only. For a graphics card add its feature at the end, for example `-- --features vulkan`.
- `build-gpu.sh` does not take an identifier. Without this option the app begins with nothing. The old data stays where it is, and the next build with the old identifier finds it again.
- Do not use `com.meetily.ai` on a Mac that also has the original [Meetily](https://github.com/Zackriya-Solutions/meetily). Both would have one data folder, and that app cannot read the database after Tandem has changed it.

To change to the new identifier, or from the original app to Tandem, [go on with a copy of the meetings](MEETINGS.md#meetings-of-another-app).

#### If your app is still called Meetily

Build Tandem with the identifier of that app, and with the same signature. Put Tandem into the same folder, delete the old app, and only then open Tandem. Your meetings, settings, keys and permissions stay, and so does your folder for recordings.

At its first start Tandem connects its command in the terminal, its hooks in coding agents and opening at login again. Two things need you:

- Codex asks you to trust the changed hooks: `/hooks`.
- Claude does not find the app any more. **Settings > Claude** says so, and has a button and a command to connect it again.

## Windows

Besides the tools from above you need the [Build Tools of Visual Studio](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with "Desktop development with C++", and [LLVM](https://releases.llvm.org) in `C:\Program Files\LLVM`. Tauri also has a [list of what Windows needs](https://v2.tauri.app/start/prerequisites/). Only x64 is supported: ONNX Runtime is bundled for nothing else.

In `frontend\`:

```powershell
# Development
.\dev-gpu.bat

# Installers
.\build-gpu.bat
```

They end every program that uses the port 3118, look for a [graphics card](GPU_ACCELERATION.md), and build the helper and the app. The installers are in `target\release\bundle\msi` and `target\release\bundle\nsis`. They have no signature, so Windows warns before it opens them.

The two files know Visual Studio 2022 and 2019. For the Build Tools of 2022 they have fixed versions in them, the compiler 14.44.35207 and the Windows SDK 10.0.22621.0. If yours are others, change the paths at their beginning.

- `dev-gpu.ps1` and `build-gpu.ps1` always use Vulkan, and do not build the helper.
- `build.bat`, `build.ps1` and `build_backup.bat` are older, and do not build it either. `build.ps1` wants a key for [updates](#updates), which Windows does not have.

A Tandem that was built before version 0.6 had [another identifier](#another-identifier), so a new one does not see its meetings. They stay where they are. The `.msi` takes the place of that app, and also of the original [Meetily](https://github.com/Zackriya-Solutions/meetily) if that is installed.

A build is made for the processor of the computer that has built it. For installers that work elsewhere, see [what the workflows do](../.github/workflows/WORKFLOWS_OVERVIEW.md#installers-for-other-processors).

## Linux

See [Building on Linux](building_in_linux.md).

## The helper for the built-in model

The built-in language model runs in a program of its own, `llama-helper`. Tauri takes it from `frontend/src-tauri/binaries/`, and no build of the app works without it. `dev-gpu.sh`, `build-gpu.sh` and the two `.bat` files with the same names build it. For the other commands do it once by hand, and again if you delete it or build for another system.

In the folder of the repository, on a Mac:

```bash
CMAKE_DISABLE_FIND_PACKAGE_OpenSSL=TRUE cargo build --release -p llama-helper --features metal
mkdir -p frontend/src-tauri/binaries
cp target/release/llama-helper "frontend/src-tauri/binaries/llama-helper-$(rustc -vV | sed -n 's/^host: //p')"
```

- On other systems leave out `--features metal`, or take `cuda` or `vulkan`. The helper has no other features: `coreml`, `openblas` and `hipblas` are only for Whisper.
- The name ends with the system for which it is built, such as `aarch64-apple-darwin`. On Windows it is `llama-helper-x86_64-pc-windows-msvc.exe`, made from `target\release\llama-helper.exe`.
- The variable in the first line keeps out OpenSSL, which the helper does not need. A part of llama.cpp does not compile with its version 4.

## Commands

From `frontend/`, when the helper is in its place:

| Command | What it does |
| --- | --- |
| `pnpm run tauri:dev` | Starts the app for development. Looks for a graphics card first |
| `pnpm run tauri:build` | Builds the app and its installers in the same way |
| `pnpm run tauri:dev:cpu`, `pnpm run tauri:build:cpu` | The same without a graphics card. On a Mac Metal stays on |
| `pnpm run tauri:dev:vulkan`, `pnpm run tauri:build:vulkan` | With a fixed choice. There are also `cuda`, `metal`, `coreml`, `openblas` and `hipblas`, see [graphics cards](GPU_ACCELERATION.md) |
| `pnpm tauri build --bundles app` | On a Mac: only the app, without a disk image |
| `pnpm run dev` | Only the interface, at `http://localhost:3118`. Without the app it has no data and no sound |

`clean_run.sh`, `clean_build.sh`, the two `.bat` files with such names and `package-app.sh` delete the installed packages or earlier results first, and do not build the helper. You do not need them.

## Tests

| Command | Where | What it checks |
| --- | --- | --- |
| `bun test tests` | `frontend/` | The interface, and the names and links in the documents. Needs [Bun](https://bun.sh) |
| `pnpm exec tsc --noEmit` | `frontend/` | The types |
| `cargo test --lib` | `frontend/src-tauri/` | The code in Rust. The helper has to be in its place |

One test, `test_builtin_mic_detection`, has always failed. Tests with real models or accounts are left out. [TINYASR.md](TINYASR.md#testing-with-real-speech), [COHERE.md](COHERE.md#testing-with-real-speech) and [CLAUDE_SUMMARIES.md](CLAUDE_SUMMARIES.md#how-it-works) tell how to run them.

## Logs and debugging

A development build writes its log to the terminal and to `logs-dev/` in the data folder, with the level Debug. A finished app writes to `logs/` there, with the level Info. For the level Debug, quit it and start it with the variable `MEETILY_DEBUG_LOG=1`: on a Mac with `open --env MEETILY_DEBUG_LOG=1 -a Tandem`, on Windows from a PowerShell in which you have set `$env:MEETILY_DEBUG_LOG="1"`. If the folder cannot be written, the log goes only to the terminal. `RUST_LOG` changes nothing.

| System | Data folder |
| --- | --- |
| macOS | `~/Library/Application Support/io.github.gaivoronsky.tandem`. It can be a link to [another place](MEETINGS.md#folder-with-all-data) |
| Windows | `%APPDATA%\io.github.gaivoronsky.tandem` |
| Linux | `${XDG_DATA_HOME:-$HOME/.local/share}/io.github.gaivoronsky.tandem` |

An app with [another identifier](#another-identifier) has that one as the name of its folder.

- In a development build the tools of the web view show what the interface does.
- For problems with sound, look in the log for the summaries of the pipeline and of the transcription: lost samples, the length of phrases, what waits, and errors.
- Take made-up speech for tests, and remove private things before you share a log.

## Updates

Only an app from [release-macos.sh](../scripts/release-macos.sh) has [updates](UPDATES.md). The script writes the address of `latest.json` into the configuration of its own copy of the source code. In [tauri.conf.json](../frontend/src-tauri/tauri.conf.json) there is none, so an app that you build yourself asks nobody, and the public one never takes its place. The updater of Tauri stays without a permission for the page. [architecture.md](architecture.md#updates) tells how it works.

### The key

An installed app takes only an archive that is signed with one key. Its public half is the `pubkey` in `tauri.conf.json`. As long as `PUBLIC_KEY_OF_TANDEM` stands there, `release-macos.sh` refuses to work. To make a key, once, from `frontend/`:

```bash
pnpm tauri signer generate -w <a file outside of the repository>
```

It asks for a password, and writes the private key into this file and the public one beside it, with the ending `.pub`. Put the content of the second one into `tauri.conf.json`. The private one and its password belong in two safe places that do not burn down together, and never into the repository.

- **If the key is lost**, no installed app can take an update any more. Everybody has to download the next version by hand, and that one has a new public key. The app says then that the file is not signed by the makers of Tandem, and has a link to the release.
- **If somebody else has it**, they still need the right to change the releases on GitHub. Make a new one at once.
- **To change it** without a download by hand, make one release that is signed with the old key and has the new public one in it. Whoever leaves out this release has to download by hand. The scripts cannot do that yet: `latest-json.mjs` checks the signature with the key in `tauri.conf.json`, which is the new one then. Teach it to take the old one for this release.

### Try an update

Everything can come from a server on your Mac. Nothing of it is in the source code: the address, a key for the test, and the plain HTTP are in a file for `--config`. An [identifier](#another-identifier) of its own keeps the test away from your meetings. From `frontend/`, with the [helper](#the-helper-for-the-built-in-model) in its place:

1. Make a key for the test, without a password: `pnpm tauri signer generate --ci -w /tmp/update/key`
2. Write `/tmp/update/old.json`, with the content of `/tmp/update/key.pub` as the `pubkey`:

   ```json
   {
     "version": "0.0.1",
     "identifier": "org.example.tandem-test",
     "plugins": {
       "updater": {
         "pubkey": "<content of key.pub>",
         "endpoints": ["http://127.0.0.1:8000/latest.json"],
         "dangerousInsecureTransportProtocol": true
       }
     }
   }
   ```

3. Build the old app, and move it to a folder where it can stay:

   ```bash
   pnpm tauri build --bundles app --config /tmp/update/old.json
   mkdir -p ~/Applications/Test
   mv ../target/release/bundle/macos/Tandem.app ~/Applications/Test/
   ```

4. Build the new one with `"version": "0.0.2"` in the same file. Pack it, sign it, and describe it:

   ```bash
   COPYFILE_DISABLE=1 tar -czf /tmp/update/Tandem.app.tar.gz -C ../target/release/bundle/macos Tandem.app
   TAURI_SIGNING_PRIVATE_KEY_PASSWORD= pnpm tauri signer sign -f /tmp/update/key /tmp/update/Tandem.app.tar.gz
   printf '{"version":"0.0.2","notes":"**A test**","platforms":{"darwin-aarch64":{"url":"http://127.0.0.1:8000/Tandem.app.tar.gz","signature":"%s"}}}' \
     "$(cat /tmp/update/Tandem.app.tar.gz.sig)" > /tmp/update/latest.json
   ```

5. Start the server with `python3 -m http.server 8000 --bind 127.0.0.1 --directory /tmp/update`. Open the old app, finish its setup, and press **Check now** in **Settings > Application**.

At the end delete the two folders, and the data in `~/Library/Application Support/org.example.tandem-test`.
