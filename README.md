<div align="center">
    <picture>
        <source media="(prefers-color-scheme: dark)" srcset="frontend/public/logo-3d.png" />
        <img src="frontend/public/logo-flat.svg" width="128" height="128" alt="" />
    </picture>
    <h1>Tandem</h1>
    <p>Records meetings, writes down what was said and summarizes it. On a Mac it also writes what you dictate into any program.</p>
</div>

Tandem grew out of [Meetily](https://github.com/Zackriya-Solutions/meetily), the open-source meeting assistant of [Zackriya Solutions](https://www.zackriya.com), and is a project of its own now. Thank you to everybody who has built it! Its makers do not support Tandem, so please do not ask them about it.

<details>
<summary>Table of Contents</summary>

- [Introduction](#introduction)
- [Why Tandem?](#why-tandem)
- [Features](#features)
- [Installation](#installation)
- [Key Features in Action](#key-features-in-action)
- [System Architecture](#system-architecture)
- [For Developers](#for-developers)
- [Contributing](#contributing)
- [License](#license)
- [Acknowledgments](#acknowledgments)

</details>

## Introduction

Tandem is a privacy-first AI meeting assistant that runs entirely on your local machine. It captures your meetings, transcribes them in real-time, and generates summaries with a local model by default. Audio and transcription stay on your device, unless you choose the voice model of a company for a dictation mode or for finished meetings. If you choose a cloud AI provider for summaries, it gets the transcript and your notes, but no audio. This makes it the perfect solution for professionals and enterprises who need to maintain complete control over their sensitive information.

## Why Tandem?

While there are many meeting transcription tools available, this solution stands out by offering:

- **Privacy First:** Everything is processed locally on your device, unless you choose a cloud service.
- **Cost-Effective:** Uses open-source AI models instead of expensive APIs.
- **Flexible:** Works offline and supports multiple meeting platforms.
- **Customizable:** Self-host and modify for your specific needs.

<details>
<summary>The Privacy Problem</summary>

Meeting AI tools create significant privacy and compliance risks across all sectors:

- **$4.4M average cost per data breach** (IBM 2024)
- **€5.88 billion in GDPR fines** issued by 2025
- **400+ unlawful recording cases** filed in California this year

Whether you're a defense consultant, enterprise executive, legal professional, or healthcare provider, your sensitive discussions shouldn't live on servers you don't control. Cloud meeting tools promise convenience but deliver privacy nightmares with unclear data storage practices and potential unauthorized access.

**Tandem solves this:** Complete data sovereignty on your infrastructure, zero vendor lock-in, and full control over your sensitive conversations.

</details>

## Features

- **Local First:** Everything is processed on your machine. Meetings only leave your computer if you choose a cloud service.
- **Real-time Transcription:** Get a live transcript of your meeting as it happens.
- **AI-Powered Summaries:** Generate summaries of your meetings using powerful language models.
- **Multi-Platform:** Native apps for Windows and macOS (Apple Silicon). On Linux, build from source.
- **Open Source:** Tandem is open source and free to use.
- **Flexible AI Provider Support:** Choose from Ollama (local), Claude, Gemini, Grok, Groq, OpenRouter, or use your own OpenAI-compatible endpoint.

## Installation

There are no downloads of Tandem here: build it from source, see [General Build Instructions](docs/BUILDING.md) or [Building on Linux](docs/building_in_linux.md).

The [installers of the original project](https://github.com/Zackriya-Solutions/meetily/releases) install Meetily. That is another app: it has nothing of what Tandem adds.

**If you had this app when it was called Meetily**, put Tandem into the same folder, delete the old app, and open Tandem then. Build it with the identifier and the signature of the old app: macOS binds the data folder, the API keys and the permissions to them. Then your meetings, settings, keys and permissions stay, and so does your folder for recordings. At its first start Tandem connects its command in the terminal, its hooks in coding agents and opening at login again. Two things need you:

- Codex asks you to trust the changed hooks: `/hooks`.
- Claude does not find the app any more. **Settings > Claude** says so, and has a button and a command to connect it again.

## Key Features in Action

### 🎯 Local Transcription

Transcribe meetings entirely on your device using **Whisper**, **Parakeet**, **TinyASR** or **Cohere Transcribe** models. No cloud required.

### 📥 Import & Retranscribe `Beta`

Import existing audio files to generate transcripts, or retranscribe any recorded meeting with a different model or language. This happens on your device, unless you [choose a company](docs/MEETINGS.md#retranscribe-with-a-model-of-a-company) for a meeting, or for all that you record.

> Contributed by [Jeremi Joslin](https://github.com/jeremi), improved by [Vishnu P S](https://github.com/p-s-vishnu) and [Mohammed Safvan](https://github.com/mohammedsafvan)

### 🤖 AI-Powered Summaries

Generate meeting summaries with your choice of AI provider. **Ollama** (local) is recommended, with support for Claude, Gemini, Grok, Groq, OpenRouter, and OpenAI.

### 🔒 Privacy-First Design

Transcription models, recordings, and transcripts are stored on your machine. Nothing of a meeting is sent anywhere, unless you choose a cloud service. Tandem collects no usage data, see the [privacy policy](PRIVACY_POLICY.md).

### 🌐 Custom OpenAI Endpoint Support

Use your own OpenAI-compatible endpoint for AI summaries. Perfect for organizations with custom AI infrastructure or preferred providers.

### 🎙️ Professional Audio Mixing

Capture microphone and system audio simultaneously with intelligent ducking and clipping prevention.

### ⚡ GPU Acceleration

Acceleration depends on the platform and build you use:

- **macOS packages:** Metal and CoreML are enabled automatically.
- **Windows packages:** Whisper is built with Vulkan support.
- **Linux:** Build from source with the acceleration configuration appropriate for your system.

CUDA is available through an appropriately configured NVIDIA source build; the standard Windows installer does not select it automatically.

## System Architecture

Tandem is a single, self-contained application built with [Tauri](https://tauri.app/). It uses a Rust-based backend to handle all the core logic, and a Next.js frontend for the user interface.

For more details, see the [Architecture documentation](docs/architecture.md).

## For Developers

If you want to contribute to Tandem or build it from source, you'll need to have Rust and Node.js installed. For detailed build instructions, please see the [Building from Source guide](docs/BUILDING.md).

## Contributing

We welcome contributions to Tandem! Before starting, read [CONTRIBUTING.md](CONTRIBUTING.md). Coding agents should also follow [AGENTS.md](AGENTS.md).

Thanks for all the contributions. Our community is what makes this project possible.

## License

Tandem's source code is under the [MIT License](LICENSE.md) - feel free to use it for your own purposes. A large part of it was made by Zackriya Solutions and the contributors of the original project.

Tandem [writes what you dictate into any program](docs/DICTATION.md), [lets you answer coding agents by voice](docs/AGENTS_BY_VOICE.md), [offers to record calls](docs/CALLS.md), [shows and controls a recording in a small window over all programs](docs/RECORDING_WINDOW.md), finds [who said what](docs/SPEAKERS.md) in saved meetings, [continues and shares them](docs/MEETINGS.md), [summarizes them with Claude Code and opens them in the Claude app for a discussion](docs/CLAUDE_SUMMARIES.md) and lets [Claude read them](docs/CLAUDE_CONNECTION.md).

It also links [TinyASR](docs/TINYASR.md), which is licensed under GPL-3.0-or-later. Applications built from this repository must therefore be distributed under the GPL.

## Acknowledgments

- We borrowed some code from [Whisper.cpp](https://github.com/ggerganov/whisper.cpp).
- We borrowed some code from [Screenpipe](https://github.com/mediar-ai/screenpipe).
- We borrowed some code from [transcribe-rs](https://crates.io/crates/transcribe-rs).
- Thanks to **NVIDIA** for developing the **Parakeet** model.
- Thanks to [istupakov](https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx) for providing the **ONNX conversion** of the Parakeet model.
- Thanks to **Cohere** for developing [Cohere Transcribe](docs/COHERE.md), and to [onnx-community](https://huggingface.co/onnx-community/cohere-transcribe-2.0-nano-ONNX) for its **ONNX conversion**. Both are licensed under Apache 2.0.
