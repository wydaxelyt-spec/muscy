# Muscy (web)

Make sped up, slowed, bass boosted and distorted songs in your browser.
Your files never leave your device.

- Speed 0.25x-4x, with or without changing pitch
- Bass boost up to +40 dB, distortion up to +30 dB at the same volume
- Opens audio and video files (what your browser can decode)
- Exports MP3 (320 kbps) or WAV

TikTok links aren't supported: a web page can't download from TikTok.
Save the video, then open the file here.

## Run locally
    python3 -m http.server -d docs
Then open http://localhost:8000.

## Publish
Repository **Settings → Pages → Deploy from a branch → main, /docs**.

## Develop
The engine is Rust (`src/`), compiled to `docs/engine.wasm` with `./build.sh`.
Tests: `cargo test --release` and `node tests/engine.mjs`.

MP3 encoding uses [lamejs](https://www.npmjs.com/package/@breezystack/lamejs) (LGPL-3.0, see `docs/lame.LICENSE.txt`).
