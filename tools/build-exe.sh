#!/bin/sh
# Raspberry Piで, Windows用のHikidashi.exeを作って bin/ に置く(K10). テストも先に通す.
set -eu
cd "$(dirname "$0")/.."
CARGO="${CARGO:-$HOME/.cargo/bin/cargo}"
"$CARGO" test -q
# マニュアルはexeに埋め込む(K14). 元のファイルの方が新しければ作り直す
if [ docs/manual-src/index.html -nt docs/index.html ]; then
  ./tools/build-manual.sh
fi
# exeの中のエラー文に手元のパス(ユーザー名を含む)が残らないよう置き換える. 後に書いたものが優先される
RUSTFLAGS="--remap-path-prefix=$HOME=/home --remap-path-prefix=$HOME/.cargo/registry/src=/cargo --remap-path-prefix=$PWD=/hikidashi" \
  "$CARGO" build --release --target x86_64-pc-windows-gnu -p hikidashi
mkdir -p bin
cp target/x86_64-pc-windows-gnu/release/hikidashi.exe bin/Hikidashi.exe
ls -l bin/Hikidashi.exe
