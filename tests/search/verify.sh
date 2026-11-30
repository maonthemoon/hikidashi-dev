#!/usr/bin/env bash
# 検索の検証(K93 V3, V4): search_simで項目を回し, NGの項目をCodex(読むだけ)に振り分けさせる.
# 使い方: bash dev/tests/search/verify.sh   (公開リポジトリのルートで)
# 出力: dev/tests/search/out/sim.txt(search_simの出力), verify.out.json(振り分け)
set -u
cd "$(git -C "$(dirname "$0")/../../.." rev-parse --show-toplevel)"
D=dev/tests/search
mkdir -p "$D/out"
[ -f "$D/user.txt" ] || uv run "$D/gen_files.py"
PATH=$HOME/.cargo/bin:$PATH cargo run -q --release -p hikidashi-core --example search_sim -- "$D/cases.toml" > "$D/out/sim.txt"
code=$?
tail -1 "$D/out/sim.txt"
[ "$code" = 2 ] && { echo "項目かデータを読めない"; exit 2; }
[ "$code" = 0 ] && { echo "NGなし"; exit 0; }
# NGの行と, それに続く上位の行(字下げした行)だけを渡す
{ cat "$D/verify-prompt.md"; echo; echo '```'; awk '/^NG /{p=1; print; next} /^  /{if(p) print; next} {p=0}' "$D/out/sim.txt"; echo '```'; } > "$D/out/verify.prompt.md"
codex exec -c 'model_reasoning_effort="high"' -s read-only -C "$PWD" --output-schema "$D/verify.schema.json" -o "$D/out/verify.out.json" - < "$D/out/verify.prompt.md" > "$D/out/verify.log" 2>&1
echo "振り分け: $D/out/verify.out.json (終了コード $?)"
