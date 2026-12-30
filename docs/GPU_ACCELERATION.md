# Graphics cards

A graphics card helps with two things: transcription with **Whisper**, and the **built-in language model** for summaries. Parakeet, TinyASR, Cohere Transcribe and the search for speakers always run on the processor. So without Whisper and the built-in model nothing here makes a difference.

Which card is used is decided when Tandem is built.

| Choice | For | Whisper | Built-in model |
| --- | --- | --- | --- |
| `metal` | Macs | yes | yes |
| `coreml` | Macs with Apple silicon | yes, together with Metal | takes Metal |
| `cuda` | NVIDIA | yes | yes |
| `vulkan` | AMD, Intel and NVIDIA | yes | yes |
| `hipblas` | AMD with ROCm, Linux only | yes | no |
| `openblas` | no card: faster calculation on the processor | yes | no |

## macOS

There is nothing to do. Whisper always has Metal, and `build-gpu.sh` builds the helper for the built-in model with it. Core ML is built in too, but it needs a file beside each Whisper model that Tandem does not download, so Metal does the work.

## Automatic choice

`pnpm run tauri:dev` and `pnpm run tauri:build`, and the scripts `dev-gpu` and `build-gpu`, ask [auto-detect-gpu.js](../frontend/scripts/auto-detect-gpu.js). It takes the first of these that fits:

| | System | Condition | Choice |
| --- | --- | --- | --- |
| 1 | macOS | Apple silicon, or else Intel | `coreml`, or else `metal` |
| 2 | Windows, Linux | `nvidia-smi` is there, and `CUDA_PATH` is set or `nvcc` is there | `cuda` |
| 3 | Linux | `rocm-smi` is there, and `ROCM_PATH` is set or `hipcc` is there | `hipblas` |
| 4 | Windows, Linux | `vulkaninfo` is there (on Windows also `C:\VulkanSDK`), and both `VULKAN_SDK` and `BLAS_INCLUDE_DIRS` are set | `vulkan` |
| 5 | Windows, Linux | `BLAS_INCLUDE_DIRS` is set | `openblas` |

Otherwise Tandem is built for the processor only. That also happens if a card is found without its tools: with `nvidia-smi` but without CUDA, for example, the script does not look for Vulkan any more. The driver alone is not enough.

## Your own choice

- **For the whole build**, on Linux and macOS: `TAURI_GPU_FEATURE=vulkan ./build-gpu.sh`. This works with `cuda`, `vulkan`, `metal` and `coreml`. It does not work with `hipblas` and `openblas`, because the script wants to build the helper with them too, and the helper does not know them.
- **For the app alone**: `pnpm run tauri:build:cuda`, or another name from the table. [Build the helper](BUILDING.md#the-helper-for-the-built-in-model) before that by hand. This is the way for `hipblas` and `openblas`.
- **Without a card**: `pnpm run tauri:build:cpu`, also with a helper that was built by hand. An empty `TAURI_GPU_FEATURE` does not switch the search off.

On Windows `dev-gpu.bat` and `build-gpu.bat` always look for the card themselves.

### CUDA on Linux

The scripts always set `CMAKE_CUDA_ARCHITECTURES=75`, also if you have set something else. For another architecture build the helper by hand, and then the app without the script. `86`, for example, is for a card for which `nvidia-smi --query-gpu=compute_cap --format=csv` says 8.6:

```bash
CMAKE_CUDA_ARCHITECTURES=86 CMAKE_CUDA_STANDARD=17 CMAKE_POSITION_INDEPENDENT_CODE=ON pnpm run tauri:build:cuda
```

## Is it used?

The build says at its beginning which choice it takes. While Tandem runs, its [log](BUILDING.md#logs-and-debugging) says it when Whisper starts.
