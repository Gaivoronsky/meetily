# Building Tandem from source

There is no download of Tandem, so everybody builds it. Development and tests happen on a Mac with Apple silicon. What is written here about Windows comes from the scripts and the workflows. Nobody has tried it with the current state.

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
- FFmpeg, from the release `ffmpeg-1` of this repository, with a check of its SHA-256. It is kept in `frontend/src-tauri/binaries/`, and the build starts it once to see whether it works.

The folder `target` in the repository can grow to tens of gigabytes.

## macOS

Tandem needs macOS 14.2 or later. Install Xcode itself: a part of the build uses `xcodebuild`, which the command line tools do not have. Open it once, so that it can finish its installation. Then choose it with `sudo xcode-select -s /Applications/Xcode.app`: the installer of Homebrew chooses the command line tools, also if Xcode is there. `xcode-select -p` shows what is chosen.

With the tools and packages from above, run in `frontend/`:

```bash
./build-gpu.sh
```

The script builds the [helper](#the-helper-for-the-built-in-model), puts it into its place and builds the app. Metal is always on. The results are in `target/release/bundle/` of the repository: `macos/Tandem.app`, and a disk image in `dmg/`. The disk image is made with the Finder, so macOS can ask whether the terminal may control it. If only the disk image fails, use the app.

`./dev-gpu.sh` does the same for development: it starts the app, and changes of the code are taken over.

### Signature and permissions

The app gets a signature without a certificate (ad hoc). macOS binds the permissions and the API keys in the keychain to the signature. So after each new build you have to allow the microphone, the system audio and Accessibility again, and macOS asks once for the keychain. If you have a certificate, set `APPLE_SIGNING_IDENTITY` to its name for the build, as the workflows do. Then they stay.

### If you had the app when it was called Meetily

Your meetings, settings, keys and permissions can stay, and so does your folder for recordings:

1. Build Tandem with the identifier of the old app and with the same signature. macOS binds the data folder, the API keys and the permissions to them. The identifier here is `com.meetily.ai`, in [tauri.conf.json](../frontend/src-tauri/tauri.conf.json).
2. Put Tandem into the same folder, delete the old app, and only then open Tandem.

At its first start Tandem connects its command in the terminal, its hooks in coding agents and opening at login again. Two things need you:

- Codex asks you to trust the changed hooks: `/hooks`.
- Claude does not find the app any more. **Settings > Claude** says so, and has a button and a command to connect it again.

The [installers of the original project](https://github.com/Zackriya-Solutions/meetily/releases) are for its own app, which has nothing of what Tandem adds.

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
- `build.bat`, `build.ps1` and `build_backup.bat` are older, and do not build it either. `build.ps1` wants a key for [updates](#updates), which Tandem does not have.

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
| macOS | `~/Library/Application Support/com.meetily.ai`. It can be a link to [another place](MEETINGS.md#folder-with-all-data) |
| Windows | `%APPDATA%\com.meetily.ai` |
| Linux | `${XDG_DATA_HOME:-$HOME/.local/share}/com.meetily.ai` |

- In a development build the tools of the web view show what the interface does.
- For problems with sound, look in the log for the summaries of the pipeline and of the transcription: lost samples, the length of phrases, what waits, and errors.
- The command `test_notification_with_auto_consent` shows a notification.
- Take made-up speech for tests, and remove private things before you share a log.

## Updates

Tandem has no automatic updates. The app has no update server, no permission to update itself, and no "Check for Updates" action.

To publish updates, set your own `endpoints` and `pubkey` and restore the `updater:default` permission and `createUpdaterArtifacts` in [tauri.conf.json](../frontend/src-tauri/tauri.conf.json), then set `UPDATES_ENABLED` in [updateService.ts](../frontend/src/services/updateService.ts) and restore the tray item in [tray.rs](../frontend/src-tauri/src/tray.rs).
