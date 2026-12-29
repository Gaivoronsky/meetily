# Cohere Transcribe

[Cohere Transcribe 2](https://huggingface.co/onnx-community/cohere-transcribe-2.0-ONNX) and [its small version Nano](https://huggingface.co/onnx-community/cohere-transcribe-2.0-nano-ONNX) are optional local transcription models next to Parakeet, Whisper and TinyASR. They run on the CPU, with the ONNX Runtime that Parakeet uses too.

| Model | Download | Parameters |
| --- | --- | --- |
| Cohere Transcribe 2 Nano | 546 MB | 450 million |
| Cohere Transcribe 2 | 2.3 GB | 2 billion |

Both are the versions with weights of 4 bits that onnx-community has converted. Meetily was tested with Nano. Nobody has run the large one with it yet. It has the same tokenizer and wants the same kind of sound, but four times as much has to be loaded and calculated.

## License

The models are licensed under [Apache 2.0](https://www.apache.org/licenses/LICENSE-2.0), and can be downloaded without an account. They are not part of the app. The code here is Meetily's own. It follows the steps of the processors in [transformers](https://github.com/huggingface/transformers), which has the same license.

## Languages

Arabic, Chinese, Dutch, English, French, German, Greek, Italian, Japanese, Korean, Polish, Portuguese, Spanish and Vietnamese.

**No others.** Speech in Russian, for example, is written down wrongly, and the model does not say so. Take Parakeet version 3, Whisper or TinyASR for it. The lists of models say this before the download, and so does a mode of dictation.

- With a chosen language that the model does not know, a recording, an import or a new transcription does not start, and the message names the language. In a dictation the model of the settings writes the text instead, if a mode has its own one, and the history tells why.
- The model can be told one language. With several of them, or with *Auto-detect*, it finds the language itself, among all 14. It does not report which one it was.
- With less than four seconds of speech, detection makes more errors, mostly words in another language. For short remarks a chosen language is safer.
- The model cannot translate. *Auto-detect, translate to English* transcribes in the spoken language.

## When to use it

Word error rates from the pages of the models (lower is better). For Chinese, Japanese and Korean in FLEURS, wrong characters are counted. They were not measured with the versions of 4 bits.

| Test | Nano | Cohere Transcribe 2 |
| --- | --- | --- |
| Open ASR Leaderboard, all 9 sets | 5.77% | 4.97% |
| FLEURS, average of the 14 languages | 4.51% | 2.99% |
| Two languages in one sentence (SwitchLingua) | 14.91% | 7.05% |

Times of Nano on an Apple M4 Max, the best of ten runs with clear synthetic voices. The large model was not measured.

| Speech | Time |
| --- | --- |
| 3 seconds | 0.1 seconds |
| 5 seconds | 0.15 seconds |
| 8 seconds | 0.2 seconds |
| 52 seconds | 1.4 seconds |

A chosen language or a detected one, every word or the clean text: the time is the same. Loading the model takes half a second. Then Meetily needs about 700 MB more memory. In a longer meeting that grows to about 1.5 GB and stays there.

## Behavior

- **Settings:** Settings > Transcription > Engine > Cohere, or Settings > Models. The files come from a pinned revision on Hugging Face, and each one gets its name only after its size and SHA-256 are right. After an error the next try goes on with the files that are missing. **Cancel** deletes what was downloaded.
- **Filler words:** the models can write every word, or leave out “um”, repeated words and false starts. Meetings, imports and new transcriptions get every word, because they show what was said. Dictations get the clean text.
- **Long speech:** the models take 35 seconds at most. Meetily cuts longer speech at quiet places, usually after about 25 seconds.
- **Silence:** as every other model here, these get only sound in which the voice detection has found a voice. Their pages say that they rarely invent words for other sound: Nano in 0.61% of the cases of a test for this.
- **Loops:** if the text of a piece ends with the same words again and again, at least four times, they are kept only once. A piece also gets no more words than somebody can say in its time.
- **Vocabulary:** the models do not take any words. The corrections after the transcription work as usual.
- **Speakers:** the text has no times for its words here, so for speakers the audio is cut where they change, as for Whisper and Parakeet.
- **Memory:** a loaded model stays for the time of **Keep the model ready**. While a meeting is recorded, a dictation with another model of Cohere takes that of the meeting, because two of them would need a lot of memory.

## Code

| Part | Location |
| --- | --- |
| Models and checksums | [catalog.rs](../frontend/src-tauri/src/cohere_engine/catalog.rs) |
| Languages | [language.rs](../frontend/src-tauri/src/cohere_engine/language.rs) |
| Spectrogram | [features.rs](../frontend/src-tauri/src/cohere_engine/features.rs) |
| Encoder, decoder and text | [model.rs](../frontend/src-tauri/src/cohere_engine/model.rs) |
| Downloads and sessions | [engine.rs](../frontend/src-tauri/src/cohere_engine/engine.rs) |
| Settings UI | [CohereModelManager.tsx](../frontend/src/components/CohereModelManager.tsx) |

## Testing with real speech

`cargo test --lib cohere_engine` runs without models. The test with a real model prints the words and times of every sound file. It needs a folder with the models as the app has them, `transcribe-2-nano` and `transcribe-2` or one of them, and WAV files with 16-bit mono sound of 16 kHz. The first letters of a file name can be its language. On macOS:

```bash
mkdir -p /tmp/cohere/models/transcribe-2-nano/onnx /tmp/cohere/speech
cd /tmp/cohere/models/transcribe-2-nano
for f in tokenizer.json onnx/{encoder_model,decoder_model_merged}_q4.onnx{,_data}; do
  curl -L -o "$f" "https://huggingface.co/onnx-community/cohere-transcribe-2.0-nano-ONNX/resolve/772ddbc4c50b683b944afd58dc48e1bbc9040797/$f"
done
cd /tmp/cohere/speech
wav() { say -v "$1" -o "$2.wav" --file-format=WAVE --data-format=LEI16@16000 "$3"; }
wav Samantha en "We should send the report to the client before Friday."
wav Anna de "Wir sollten den Bericht vor Freitag an den Kunden schicken."
```

Then, from `frontend/src-tauri`:

```bash
COHERE_TEST_DIR=/tmp/cohere/models COHERE_TEST_SPEECH=/tmp/cohere/speech cargo test --release --lib cohere_engine::engine -- --ignored --nocapture
```
