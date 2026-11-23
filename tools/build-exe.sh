#!/bin/sh
# Raspberry Piで, Windows用のHikidashi.exeを作って bin/ に置く(K10). テストも先に通す.
set -eu
cd "$(dirname "$0")/.."
CARGO="${CARGO:-$HOME/.cargo/bin/cargo}"
"$CARGO" test -q
"$CARGO" build --release --target x86_64-pc-windows-gnu -p hikidashi
mkdir -p bin
cp target/x86_64-pc-windows-gnu/release/hikidashi.exe bin/Hikidashi.exe
ls -l bin/Hikidashi.exe
