# Workflows

These workflows were made for Meetily. They build the app on the computers of GitHub. All of them are started by hand, and nothing runs after a push or for a pull request. The download of Tandem for macOS is built on a Mac and not here, so you do not need them to use or to change it.

**This repository has no secrets.** Everything that signs an app needs some, so it fails here. Builds without a signature need nothing. What follows was read from the files. It does not say when a workflow has last run through.

| File | Name in Actions | What it does | Here |
| --- | --- | --- | --- |
| [build-devtest.yml](build-devtest.yml) | Build and Test - DevTest | Builds for macOS, Windows, Ubuntu 22.04 and 24.04. Without a signature, unless **Sign the build** is on | The one to take. Leave the signature off |
| [build-macos.yml](build-macos.yml) | Build and Test - macOS | Only for Apple silicon | Switch **Sign the build** off, it is on at first |
| [build-windows.yml](build-windows.yml) | Build and Test - Windows | Only x64 | Switch **Sign the build** off, it is on at first |
| [build-linux.yml](build-linux.yml) | Build and Test - Linux | One version of Ubuntu, with the packages that you choose. The first switch builds the packages of a release instead, and ignores the other choices | **Sign the build** changes nothing |
| [build-test.yml](build-test.yml) | Build Test | All systems, always with signatures | Only the part for Linux needs no secrets |
| [release.yml](release.yml) | Release | Makes a draft of a release, builds for all systems with signatures and puts the files into it | Cannot work, see [below](#release) |
| [build.yml](build.yml) | Build | A part of `build-linux.yml`, `build-test.yml` and `release.yml`. It cannot be started alone | |
| [pr-main-check.yml](pr-main-check.yml) | Validation Check | Reads the version and looks at its form. Builds nothing | Works |

To start one: **Actions**, the workflow at the left, **Run workflow**. That needs the right to write to the repository. In a fork you can do it yourself.

The results are in the page of the run, under **Artifacts**. Those of `build-devtest.yml` are kept for 14 days, the others for 30. Nobody vouches for these apps with a signature, so macOS and Windows warn before they open them. Somebody who passes on such an app does that [under the GPL](../../README.md#license).

## Release

`release.yml` stops at several places here:

- It signs the apps for macOS and Windows, for which there are no secrets.
- It wants signed files for automatic updates. The app does not make them here: `createUpdaterArtifacts` is off in [tauri.conf.json](../../frontend/src-tauri/tauri.conf.json), and the private key is not on GitHub. Those for macOS come from [release-macos.sh](../../scripts/release-macos.sh), see [Updates](../../docs/BUILDING.md#updates).
- It begins with the draft of the release, which stays when the rest fails. Delete it then.

It takes the version from `tauri.conf.json`, and stops if there is a tag for it already.

## Secrets

| For | Names |
| --- | --- |
| The signature for macOS, and the check by Apple | `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`, `KEYCHAIN_PASSWORD`, `APPLE_ID`, `APPLE_PASSWORD`, `APPLE_TEAM_ID` |
| The signature for Windows, by DigiCert KeyLocker | `SM_HOST`, `SM_API_KEY`, `SM_CLIENT_CERT_FILE_B64`, `SM_CLIENT_CERT_PASSWORD`, `SM_CODE_SIGNING_CERT_SHA1_HASH` |
| Files for updates | `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` |

`APPLE_ID_PASSWORD`, `MEETILY_RSA_PUBLIC_KEY`, `SUPABASE_URL` and `SUPABASE_ANON_KEY` are also in the files, but nothing uses them: Tauri reads `APPLE_PASSWORD`, and the code of Tandem none of the others. The variable `MEETILY_DOODLE_URL` is the address of a seasonal picture for the sidebar. Without it the app asks for none.

## Graphics cards in these builds

| System | Whisper | The helper for the built-in model |
| --- | --- | --- |
| macOS | Metal | Metal |
| Windows | Vulkan | processor, in `build-devtest.yml` Vulkan |
| Linux | OpenBLAS on the processor. In `build.yml` Vulkan | processor, in `build.yml` Vulkan |

[Graphics cards](../../docs/GPU_ACCELERATION.md) has more about the choices.

## Installers for other processors

A normal build fits the processor of the computer that has built it, and can fail on an older one. For Windows, and in `build.yml` also for Linux, the workflows prevent that:

- `CMAKE_PROJECT_INCLUDE` leads to [force-portable-ggml.cmake](../force-portable-ggml.cmake), which sets `GGML_NATIVE` to `OFF` for whisper.cpp. Plain `GGML_*` variables and `WHISPER_NATIVE=OFF` do not reach it.
- `RUSTFLAGS=-C target-cpu=x86-64-v2` does the same for the code in Rust, and only for that.
- Before the installers are made, [verify-portable-ggml.cjs](../verify-portable-ggml.cjs) reads the settings with which whisper.cpp was built, and stops the build if they are for one processor or use AVX-512. Do not go around it: look for the reason.
- The cache for these builds has a name of its own, so that nothing comes from a normal build.

Such an app needs a processor with AVX2.

All of them use [Rust 1.99.1](../../docs/BUILDING.md#what-you-need) and pnpm 9.15.9. When you change one thing here, change it in every file that has it.
