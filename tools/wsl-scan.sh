#!/usr/bin/env bash
# WSLの中でホーム配下のファイルを数えて時間を測る(D4). HikidashiProbe.exeの「WSLのホーム(Windowsから)」と比べる.
# 使い方: bash tools/wsl-scan.sh  (対象を変えるなら bash tools/wsl-scan.sh <フォルダー>)
set -u
root="${1:-$HOME}"
prune=( -name node_modules -o -name .git -o -name .venv -o -name venv -o -name __pycache__ -o -name .cache -o -name .gradle -o -name .m2 -o -name .nuget )

echo "# WSL側の走査"
echo "ディストリ: ${WSL_DISTRO_NAME:-不明}, 対象: ${root/#$HOME/~}"
for pass in 1 2; do
  start=$(date +%s%N)
  count=$(find "$root" \( "${prune[@]}" \) -prune -o -print 2>/dev/null | wc -l)
  end=$(date +%s%N)
  echo "${pass}回目: ${count}件, $(( (end - start) / 1000000 ))ms (find)"
done
out="/tmp/hikidashi-wsl-list.txt"
start=$(date +%s%N)
find "$root" \( "${prune[@]}" \) -prune -o -print 2>/dev/null > "$out"
end=$(date +%s%N)
echo "一覧をファイルに書き出す: $(( (end - start) / 1000000 ))ms, $(du -h "$out" | cut -f1) (中身は送らなくてよい)"
rm -f "$out"
