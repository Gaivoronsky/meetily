# Building Tandem on Linux

Tandem is developed on a Mac. Recording, transcription and summaries are made for Linux too, but **nobody has tested the current state there**. What works only on a Mac is in the [README](../README.md#what-works-where). The packages below come from the [workflow for Linux](../.github/workflows/build-linux.yml) and from the documentation of Tauri, and were not tried on a fresh system.

## Packages

On Ubuntu 22.04 or later:

```bash
sudo apt update
sudo apt install build-essential cmake git curl wget file pkg-config clang libssl-dev \
  libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev patchelf libxdo-dev \
  libasound2-dev libpulse-dev libx11-dev libxtst-dev libxrandr-dev
```

For other distributions, Tauri has a [list of its own packages](https://v2.tauri.app/start/prerequisites/#linux). Add CMake, Clang and the development packages of ALSA and PulseAudio.

You also need Rust 1.99.1, Node.js and pnpm 9.15.9, see [What you need](BUILDING.md#what-you-need).

## Build

Run all of this in `frontend/`. The scripts do not work from the folder above.

```bash
pnpm install --frozen-lockfile

# Development
./dev-gpu.sh

# Packages
./build-gpu.sh
```

Both look for a graphics card, build the [helper for the built-in model](BUILDING.md#the-helper-for-the-built-in-model), put it into its place, and start or build the app. The results are in `target/release/bundle/` of the repository, in `deb/` and `appimage/`.

`build-gpu.sh` sets `NO_STRIP=true`, because the AppImage could not be made otherwise.

A Tandem that was built before version 0.6 had [another identifier](BUILDING.md#another-identifier), so a new one does not see its meetings. They stay where they are. If you build with the old identifier, put `NO_STRIP=true` before the command. The `.deb` takes the place of that app, and also of the original [Meetily](https://github.com/Zackriya-Solutions/meetily) if that is installed.

## Graphics cards

Without the tools of the maker of the card, Tandem is built for the processor only. That is the usual case, and needs nothing more.

| Card | What the scripts look for | What to install |
| --- | --- | --- |
| NVIDIA | `nvidia-smi`, and `nvcc` or `CUDA_PATH` | The driver and the [CUDA Toolkit](https://developer.nvidia.com/cuda-downloads) |
| AMD | `rocm-smi`, and `hipcc` or `ROCM_PATH` | [ROCm](https://rocm.docs.amd.com) |
| Any, with Vulkan | `vulkaninfo`, `VULKAN_SDK` and `BLAS_INCLUDE_DIRS` | The [Vulkan SDK](https://vulkan.lunarg.com/sdk/home) and OpenBLAS |

For Vulkan with the packages of Ubuntu the two variables are:

```bash
export VULKAN_SDK=/usr
export BLAS_INCLUDE_DIRS=/usr/include/x86_64-linux-gnu
```

- **ROCm does not work with the scripts.** They want to build the helper with it, and the helper does not know it. The same is true if only `BLAS_INCLUDE_DIRS` is set, which chooses OpenBLAS. [Build the helper by hand](BUILDING.md#the-helper-for-the-built-in-model) then, and the app with `pnpm run tauri:build:hipblas` or `pnpm run tauri:build:openblas`.
- For another choice than the automatic one, for CUDA with a newer card, and for what a card is used at all, see [Graphics cards](GPU_ACCELERATION.md).

## Sound with PipeWire and PulseAudio

### System audio requirements

Linux system-audio capture requires a running PulseAudio-compatible server:
either PulseAudio or PipeWire with its PulseAudio compatibility service
(`pipewire-pulse`, called `pipewire-pulseaudio` on Fedora). PipeWire alone is
insufficient. Users already running PulseAudio do not need to install PipeWire.
Minimal or customized installations may omit the compatibility service; see the
[Fedora documentation](https://fedoraproject.org/wiki/Changes/DefaultPipeWire) and
[Debian documentation](https://wiki.debian.org/PipeWire).

If the server cannot be reached, system audio is unavailable. Ensure PulseAudio
or PipeWire’s PulseAudio compatibility service is running.

DEB packages declare `libpulse0` and `libasound2`, alongside `libvulkan1`, as
runtime dependencies. These client libraries do not install or select an audio
server.

On Linux, the **Microphone** and **System audio** pickers are populated directly
from PulseAudio/PipeWire introspection. The labels you see in Tandem are the
same ones shown by the desktop's native audio settings (KDE, GNOME, etc.).

- **Microphone** lists real input sources (`alsa_input.*`) with their human-readable
  descriptions. Sink monitors are excluded because they appear under **System audio**.
- **System audio** lists playback sinks and captures through each sink's monitor
  source, also using the server's own descriptions.

The available entries depend on the **active card profile**, exactly as in the
system settings: a USB headset set to output-only profile will not show up as a
microphone.

If no PulseAudio/`pipewire-pulse` server is reachable, Tandem falls back to a
small whitelist of ALSA microphone endpoints (`default`, `pipewire`, `pulse`).
This fallback does not provide system-audio capture.

If a PulseAudio source or sink list callback fails, Tandem rejects the entire
inventory rather than using an empty or partial list as evidence of device loss
or a reason to select ALSA fallback. The device monitor retains its previous
snapshot until a successful poll.

### Recording device selection

The default microphone and the default system audio follow changes to the OS default
while recording, checked approximately every two seconds. Explicit device
selections stay pinned until unavailable. An unavailable microphone port is
treated as device loss; unknown port availability remains usable. Automatic
fallback preserves the saved selection and stays fixed for that meeting.
Switching between speakers and headphones on the same output device does not
require restarting system-audio capture.

## If something fails

| Message or problem | What to do |
| --- | --- |
| "NVIDIA GPU detected but CUDA not installed" | Install the CUDA Toolkit, or set `CUDA_PATH`. `nvcc --version` has to work |
| "Vulkan detected but missing dependencies" | Set both variables from above |
| `llama-helper` "does not contain this feature" | See the remark about ROCm above |
| Everything is built, but Whisper is slow | Look at the beginning of the output for the choice of the card. The driver alone is not enough |

If that does not help, open an [issue](https://github.com/Gaivoronsky/tandem/issues) with your distribution, your card and the output of the script.
