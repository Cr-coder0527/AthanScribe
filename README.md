# AthanScribe

Burmese speech-to-text desktop app (Tauri v2 + Rust workspace).

## Structure

- `crates/athanscribe-core` — core library (version, shared logic)
- `crates/athanscribe-cli` — command-line binary
- `src-tauri` — Tauri v2 desktop app (`org.athanscribe.app`)
- `src` — React + TypeScript frontend (Vite)

## Development

```sh
npm install
npm run tauri dev        # launch the desktop app
npm run build            # build the frontend into dist/
cargo check --workspace  # type-check all Rust crates
cargo test -p athanscribe-core
cargo run -p athanscribe-cli
```
