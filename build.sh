#!/usr/bin/env bash
# Builds the codec and puts it next to the page as muzak.wasm
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
cargo build --release --quiet --lib --target wasm32-unknown-unknown --manifest-path "$here/codec/Cargo.toml"
cp "$here/codec/target/wasm32-unknown-unknown/release/muzak.wasm" "$here/muzak.wasm"
echo "built $here/muzak.wasm: $(wc -c < "$here/muzak.wasm" | tr -d ' ') bytes"
