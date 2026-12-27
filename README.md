# AthanScribe

Burmese speech-to-text desktop app (Tauri v2 + Rust workspace).

## Structure

- `crates/athanscribe-core` — core library: models, SQLite persistence, audio
  preprocessing (`ffprobe`/`ffmpeg`), Myanmar Unicode/Zawgyi handling, chunk
  merging, pluggable ASR (`MockTranscriber`, Python sidecar adapter), model
  catalog/downloader, exporters and the pipeline orchestrator
- `crates/athanscribe-core/sidecar/athanscribe_sidecar.py` — reference Python
  sidecar script bundled into the app data directory on startup
- `crates/athanscribe-cli` — command-line binary (`probe <audio-file>`)
- `src-tauri` — Tauri v2 desktop app (`org.athanscribe.app`) and IPC commands
- `src` — React + TypeScript frontend (Vite)

## Requirements

- Rust 1.85+ (edition 2024), Node 20+ (22 recommended)
- `ffmpeg` and `ffprobe` on `PATH` — used at runtime for audio probing and
  transcoding to 16 kHz mono PCM WAV. **The app does not bundle ffmpeg binaries
  yet**; install it with Homebrew (`brew install ffmpeg`), your package manager
  (Linux), or from ffmpeg.org (Windows). Without it, jobs fail with a clear
  "required tool `ffprobe` was not found on PATH" error.
- For local model transcription: `python3` on `PATH` and the optional Python
  packages for the backend you use (see below). `MockTranscriber` needs nothing.

## Development

```sh
npm install
npm run tauri dev        # launch the desktop app
npm run build            # build the frontend into dist/
cargo check --workspace  # type-check all Rust crates
cargo test -p athanscribe-core
cargo run -p athanscribe-cli
```

## Local inference (Python sidecar)

`create_and_start_job` routes by the engine picked in the Transcribe tab:

- **MockTranscriber** — deterministic offline Burmese sample output for tests
  and UI work.
- **An installed catalog model** — runs `python3 <sidecar>.py` once per audio
  chunk through `PythonSidecarTranscriber`. The sidecar script is bundled via
  `include_str!` and written to `<app-data>/sidecar/athanscribe_sidecar.py` at
  startup.

Before starting a job the backend verifies the model is marked installed, its
file exists on disk and (when a SHA-256 was recorded) that its checksum still
matches; failures surface as actionable messages in the UI
(`model file ... is missing`, `checksum mismatch`, `required tool python3 ...`,
or the sidecar's stderr such as a missing Python package).

Protocol per chunk: the sidecar receives
`--backend <gguf|onnx|seamless> --audio <chunk.wav> --start-ms <ms> --end-ms <ms> --language my --model <path>`
and must print `{"segments":[{"start_ms":..,"end_ms":..,"text":"..","speaker":null}]}`
on stdout (absolute job-timeline timestamps, canonical Myanmar Unicode). Non-zero
exit codes fail the chunk with the stderr text.

Backend packages (optional; the core never links ML runtimes):

| Backend | Script mode | Needs |
| --- | --- | --- |
| `seamless` (Python sidecar) | SeamlessM4T v2 | `transformers`, `torch`, `soundfile` |
| `onnx` (ONNX) | Whisper fine-tune ONNX | `optimum[onnxruntime]`, `transformers` |
| `gguf` (GGUF) | whisper.cpp | `whisper-cli` on `PATH` or `ATHANSCRIBE_WHISPER_CLI` |

Environment overrides: `ATHANSCRIBE_PYTHON` (interpreter, default `python3`),
`ATHANSCRIBE_SIDECAR_SCRIPT` (custom script path), `ATHANSCRIBE_WHISPER_CLI`
(whisper.cpp binary). In-process GGUF/ONNX execution (`LocalModelRunner`)
remains a stub; installed models currently run through the sidecar.

## Model catalog & licenses

The catalog in `crates/athanscribe-core/src/models_manager.rs` lists three
curated tiers. **Download URLs, sizes and file names are placeholders** chosen
as catalog defaults — verify them against upstream releases before relying on
them (pull requests welcome). Checksums are `None` where upstream publishes
none, but every install computes and stores the actual SHA-256.

| Model id | Tier | Backend | License |
| --- | --- | --- | --- |
| `omniasr-burmese-gguf` | Fast | GGUF (whisper.cpp) | CC BY-NC 4.0 (non-commercial) |
| `whisper-small-myanmar-onnx` | Balanced | ONNX | Apache-2.0 |
| `seamless-m4t-v2-large` | High accuracy (research) | Python sidecar | CC BY-NC 4.0 (non-commercial) |

Non-commercial license notes are shown in the Models tab and on each model
card. Re-check upstream licenses before redistribution or commercial use.

## GitHub Actions

- `.github/workflows/ci.yml` — on push/PR: installs Linux Tauri v2 + ffmpeg
  dependencies, runs `cargo check --workspace`, `cargo test -p athanscribe-core`
  and `npm ci && npm run build`.
- `.github/workflows/release.yml` — on tag push (`v*`) or manual dispatch:
  builds Tauri v2 bundles with `tauri-apps/tauri-action` for macOS (`.dmg`/app,
  arm64 + x86_64), Windows (`.msi`/`.exe`) and Linux (`.AppImage`/`.deb`), and
  attaches them to a **draft** GitHub Release.

Packaging assumptions and follow-ups:

- **Signing/notarization**: bundles are unsigned by default. Set
  `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`,
  `APPLE_ID`, `APPLE_PASSWORD` and `APPLE_TEAM_ID` secrets for notarized macOS
  builds, and a Windows code-signing certificate for signed MSI/EXE installers.
- **ffmpeg bundling**: release bundles do not ship `ffmpeg`/`ffprobe`; end users
  must install them, or a later milestone can bundle static binaries as Tauri
  sidecars/resources.
- **Python sidecar**: the released app ships the script but not Python or the
  ML packages; local model inference requires the user's environment described
  above.

## License

Copyright (C) 2026 Nay Lin Tun.

AthanScribe's source code is licensed under the **GNU Affero General Public
License v3.0 or later (`AGPL-3.0-or-later`)** — see [LICENSE](LICENSE). The
AGPL's network-use clause requires modified versions and network-hosted forks
(including proprietary hosted versions) to publish their source code under the
same license, which prevents closed-source forks and proprietary hosted
versions.

Downloaded ASR model weights are **not** covered by the AGPL: they remain
governed separately by their own upstream licenses (for example `CC BY-NC 4.0`
for the OmniASR GGUF and SeamlessM4T v2 tiers, and `Apache-2.0` for the Whisper
fine-tune). Review those terms before use, redistribution or commercial
deployment.
