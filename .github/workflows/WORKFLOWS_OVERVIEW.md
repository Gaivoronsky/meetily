# The workflow

[build-devtest.yml](build-devtest.yml), in Actions **Build and Test - DevTest**, builds the app on the computers of GitHub for macOS, Windows, Ubuntu 22.04 and 24.04. It shows whether Tandem can still be built for systems that nobody here has. Nothing starts it after a push or for a pull request. On 2 January 2027 it has built all four. That says nothing about how the app works there: **nobody has tried the results**.

To start it: **Actions**, the workflow at the left, **Run workflow**. That needs the right to write to the repository. In a fork you can do it yourself. It needs no secrets.

The results are in the page of the run, under **Artifacts**, for 14 days. Nobody vouches for these apps with a signature, so macOS and Windows warn before they open them. Somebody who passes on such an app does that [under the GPL](../../README.md#license).

The download of Tandem for macOS does not come from here. It is built on a Mac with [release-macos.sh](../../scripts/release-macos.sh), see [A release](../../docs/BUILDING.md#a-release).

## Graphics cards in these builds

| System | Whisper | The helper for the built-in model |
| --- | --- | --- |
| macOS | Metal | Metal |
| Windows | Vulkan | Vulkan |
| Linux | OpenBLAS on the processor | processor |

[Graphics cards](../../docs/GPU_ACCELERATION.md) has more about the choices.

## Installers for other processors

A normal build fits the processor of the computer that has built it, and can fail on an older one. For Windows the workflow prevents that:

- `CMAKE_PROJECT_INCLUDE` leads to [force-portable-ggml.cmake](../force-portable-ggml.cmake), which sets `GGML_NATIVE` to `OFF` for whisper.cpp. Plain `GGML_*` variables and `WHISPER_NATIVE=OFF` do not reach it.
- `RUSTFLAGS=-C target-cpu=x86-64-v2` does the same for the code in Rust, and only for that.
- Before the installers are made, [verify-portable-ggml.cjs](../verify-portable-ggml.cjs) reads the settings with which whisper.cpp was built, and stops the build if they are for one processor or use AVX-512. Do not go around it: look for the reason.
- The cache for this build has a name of its own, so that nothing comes from a normal build.

Such an app needs a processor with AVX2.
