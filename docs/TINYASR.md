# TinyASR transcription

[TinyASR](https://github.com/dkaraush/tinyasr) is an optional local transcription engine next to Parakeet and Whisper. It runs on the CPU. Each model covers one group of languages and is a 29–38 MB download; Parakeet v3 is 670 MB.

## License

The `tinyasr` crate and [its models](https://huggingface.co/TelegramMessenger/TinyASR) are licensed under **GPL-3.0-or-later**, and the crate is linked into the application. Tandem's own source code stays under the [MIT License](../LICENSE.md), but **an application built from this tree must be distributed under the GPL**, together with its complete source code. The license text ships with the app ([GPL-3.0.txt](../frontend/src-tauri/licenses/GPL-3.0.txt)).

To build without the GPL, remove the `tinyasr` dependency and `frontend/src-tauri/src/tinyasr_engine/`.

## When to use it

Word error rate on FLEURS, from the [TinyASR author's benchmark](https://dkaraush.github.io/tinyasr/benchmark.html) (lower is better):

| Language | TinyASR | Parakeet v3 | Whisper large-v3-turbo |
| --- | --- | --- | --- |
| English | 7.8% | 4.9% | 4.7% |
| Russian | 5.1% | 4.8% | 3.7% |

Prefer Parakeet when it supports your language. TinyASR is useful when download size matters or when Parakeet does not have the language.

## Behavior

- **Settings:** Settings > Transcription > Engine > TinyASR. Models are downloaded from a pinned Hugging Face revision and verified with SHA-256 before use. Two small shared files (voice activity and language detection, 5.5 MB together) come with the first model.
- **Language:** TinyASR recognizes exactly one language at a time. Select one language, or several if the meeting mixes them (for example Russian and English): the `tinylid` model then picks one of the selected languages for every speech segment. Short phrases that follow each other are one segment, so two languages in quick turns can be written in one of them. *Auto-detect* chooses among all languages of the model. Short or unclear segments keep the language detected before.
- **Unsupported language:** a recording or import does not start if the selected language is not in the model.
- **Translation:** TinyASR cannot translate. *Auto-detect, translate to English* transcribes in the spoken language.
- **Confidence:** TinyASR does not report confidence scores.

## Updates

Automatic updates are off in this fork. Official Meetily builds do not include TinyASR, so installing one would remove it. The app has no update server, no permission to update itself, and no "Check for Updates" action. To get changes from Meetily, merge its repository and rebuild.

To publish updates for the fork, set your own `endpoints` and `pubkey` and restore the `updater:default` permission and `createUpdaterArtifacts` in [tauri.conf.json](../frontend/src-tauri/tauri.conf.json), then set `UPDATES_ENABLED` in [updateService.ts](../frontend/src/services/updateService.ts) and restore the tray item in [tray.rs](../frontend/src-tauri/src/tray.rs).

## Code

| Part | Location |
| --- | --- |
| Models and checksums | [catalog.rs](../frontend/src-tauri/src/tinyasr_engine/catalog.rs) |
| Language selection | [language.rs](../frontend/src-tauri/src/tinyasr_engine/language.rs) |
| Downloads | [download.rs](../frontend/src-tauri/src/tinyasr_engine/download.rs) |
| Loading and transcription | [engine.rs](../frontend/src-tauri/src/tinyasr_engine/engine.rs) |
| Settings UI | [TinyAsrModelManager.tsx](../frontend/src/components/TinyAsrModelManager.tsx) |

The crate is pinned to `0.1.0` from crates.io. Its repository has newer code, but contains about 2 GB of models and history, which every clean build would have to fetch.

## Testing with real speech

`cargo test --lib tinyasr` runs without models. The test with a real model needs a folder with the uncompressed `en-ru-uk.tzf`, `silero_vad.onnx` and `tinylid.bin`, and speech samples as 16 kHz mono 32-bit float PCM. On macOS:

```bash
mkdir -p /tmp/tinyasr && cd /tmp/tinyasr
for f in en-ru-uk.tzf silero_vad.onnx tinylid.bin; do
  curl -L "https://huggingface.co/TelegramMessenger/TinyASR/resolve/7a22af6ecb5b28aab96afb92be6b528b079a4d7d/models/$f.gz" | gunzip > "$f"
done
say -v Samantha -o en.aiff "Today we will review the budget for the next quarter."
say -v Milena -o ru.aiff "Сегодня мы обсудим бюджет на следующий квартал."
say -v Lesya -o uk.aiff "Сьогодні ми обговоримо бюджет на наступний квартал."
for l in en ru uk; do ffmpeg -i $l.aiff -ar 16000 -ac 1 -f f32le $l.f32; done
```

Then, from `frontend/src-tauri`:

```bash
TINYASR_TEST_DIR=/tmp/tinyasr cargo test --lib tinyasr -- --ignored
```

With `both_sides` instead of `tinyasr` the English and the Russian voice speak at the same time, as the two sides of a call.
