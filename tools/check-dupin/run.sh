#!/usr/bin/env bash
# dupin(GPL)のコードがHikidashiに入っていないかを照合する(2026-12-07の定点観測で使った).
# 使い方: dev/tools/check-dupin/run.sh [v1のworktree]
#   公開の main, dev, v1の作業ツリー(既定は wip/v1 の worktree)を書き出し, dupinの最新と比べる.
# 見方: exact(同じトークンが30個続く), norm(名前と数と文字列を伏せて80個), lines(40文字以上の同じ行).
#   2026-12-07の時点では, 一番長い一致は36トークンで, どれも use, derive, 日付の計算式などの決まった書き方だった.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)            # 公開リポジトリ(hikidashi)
v1=${1:-$root/../hikidashi-v1}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
git clone -q --depth 1 https://github.com/dupinapp/dupin.git "$work/dupin"
git clone -q --depth 1 https://github.com/dupinapp/dupin-extension-framework.git "$work/fw"
mkdir -p "$work/hk/main" "$work/hk/v1" "$work/hk/dev"
git -C "$root" archive HEAD | tar -x -C "$work/hk/main"
git -C "$root/dev" archive HEAD | tar -x -C "$work/hk/dev"
(cd "$v1" && git ls-files -co --exclude-standard -z | xargs -0 tar -cf - 2>/dev/null) | tar -x -C "$work/hk/v1"
echo "dupin: $(git -C "$work/dupin" log -1 --format='%h %ad' --date=short)"
H=("$work/hk/main" "$work/hk/v1" "$work/hk/dev")
python3 -I "$here/overlap.py" "$work/dupin" "${H[@]}" --mode exact --k 30 --show 15
python3 -I "$here/overlap.py" "$work/dupin" "${H[@]}" --mode norm --k 80 --show 15
python3 -I "$here/overlap.py" "$work/fw" "${H[@]}" --mode exact --k 30 --show 10
python3 -I "$here/lines.py" "$work/dupin" "${H[@]}" | head -40
