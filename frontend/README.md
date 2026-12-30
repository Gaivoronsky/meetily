# The app

Everything of Tandem except the helper for the built-in model (`llama-helper/`) is in this folder.

| Folder | What is in it |
| --- | --- |
| `src/` | The interface, in Next.js 14 and Tailwind CSS |
| `src-tauri/src/` | The core in Rust: sound, transcription, dictation, database, summaries |
| `src-tauri/recording-window/` | The windows over other programs, the menu bar and the keys of macOS, in Swift |
| `src-tauri/build/` | Downloads FFmpeg, on Windows also ONNX Runtime, and compiles the Swift part |
| `src-tauri/templates/` | [Templates of summaries](src-tauri/templates/README.md) |
| `src-tauri/migrations/` | Changes of the database, in their order |
| `tests/` | Tests of the interface and of the documents |
| `public/` | Pictures of the interface |
| `scripts/` | Looks for a graphics card before a build |

- [Building Tandem from source](../docs/BUILDING.md), with all commands and the tests
- [Architecture](../docs/architecture.md)
- [Design of the interface](../docs/DESIGN.md)
- [Where to find what](../AGENTS.md#source-map)
