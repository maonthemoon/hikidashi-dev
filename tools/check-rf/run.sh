#!/bin/sh
# RFの計算(crates/core/src/calc.rs)をscikit-rfと突き合わせる(K64).
# rfdumpをビルドし(出力はルートのtarget/), check_rf.pyで比べる. 最後に「OK n / NG 0」なら一致.
set -eu
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../../.." && pwd)"
CARGO="${CARGO:-$HOME/.cargo/bin/cargo}"
cp "$ROOT/Cargo.lock" "$HERE/rfdump/Cargo.lock" # 本体と同じ版の依存でビルドする
CARGO_TARGET_DIR="$ROOT/target" "$CARGO" build --release --offline --quiet --manifest-path "$HERE/rfdump/Cargo.toml"
RFDUMP="$ROOT/target/release/rfdump" uv run -q "$HERE/check_rf.py"
