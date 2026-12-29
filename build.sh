#!/bin/sh
# Rebuilds docs/engine.wasm. Needs the wasm32-unknown-unknown Rust target.
set -e
cd "$(dirname "$0")"
cargo build --release --target wasm32-unknown-unknown
cp target/wasm32-unknown-unknown/release/muscy_engine.wasm docs/engine.wasm
