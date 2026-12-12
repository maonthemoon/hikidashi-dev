#!/bin/sh
# v1の試し版(版は1.0.0-preview.N)のexeを作り, hikidashi-devのv1-previewブランチにcommitしてpushする(X45).
# 使い方: dev/tools/build-v1-preview.sh N
# 元はdevにpushしたwip/v1. Cargo.tomlの版は一時的なworktreeの中だけで書き換え, wip/v1にはcommitしない
# (wip/v1の版を変えると, mainを取り込むたびに版の行がぶつかるため).
# v1-previewのチェックアウトは ../hikidashi-v1-preview (orphanのブランチ. 中身はリリースのZIPと同じファイル, それをまとめたHikidashi-v1-preview.zip, README.md).
set -eu
N="${1:?使い方: build-v1-preview.sh N (1.0.0-preview.N の N)}"
VER="1.0.0-preview.$N"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
PREV="${PREV:-$ROOT/../hikidashi-v1-preview}"
CARGO="${CARGO:-$HOME/.cargo/bin/cargo}"
TARGET="${CARGO_TARGET_DIR:-$HOME/.cache/hikidashi-v1-preview-target}"

git -C "$ROOT" fetch -q dev
git -C "$ROOT" fetch -q origin
# mainの直しを取りこぼしていないか(AGENTS.mdの「v1の作業」)
if [ -n "$(git -C "$ROOT" log --oneline dev/wip/v1..origin/main)" ]; then
  echo "mainにwip/v1へ入っていないcommitがある. 先にmainをwip/v1にmergeしてe2eを回す" >&2
  git -C "$ROOT" log --oneline dev/wip/v1..origin/main >&2
  exit 1
fi
[ -d "$PREV/.git" ] || [ -f "$PREV/.git" ] || { echo "$PREV がない(v1-previewのチェックアウト)" >&2; exit 1; }
[ -z "$(git -C "$PREV" status --porcelain)" ] || { echo "$PREV にcommitしていない変更がある" >&2; exit 1; }
git -C "$PREV" pull -q --ff-only dev v1-preview 2>/dev/null || true

SRC="$(git -C "$ROOT" rev-parse dev/wip/v1)"
SHORT="$(git -C "$ROOT" rev-parse --short dev/wip/v1)"
TMP="$(mktemp -d)"
cleanup() { git -C "$ROOT" worktree remove --force "$TMP/src" 2>/dev/null || true; rm -rf "$TMP"; }
trap cleanup EXIT
git -C "$ROOT" worktree add -q --detach "$TMP/src" "$SRC"
cd "$TMP/src"

# 版をCargo.tomlの[workspace.package]とCargo.lockのワークスペースのクレートだけ書き換える(e2e.ymlの試し版と同じ)
python3 - "$VER" <<'EOF'
import pathlib, re, sys
new = sys.argv[1]
toml = pathlib.Path("Cargo.toml")
text = toml.read_text(encoding="utf-8")
sec = re.search(r'(?ms)^\[workspace\.package\][ \t]*\r?\n(.*?)(?=^\[|\Z)', text)
ver = re.search(r'(?m)^version[ \t]*=[ \t]*"([^"]+)"', sec.group(1)) if sec else None
if not ver:
    raise SystemExit("Cargo.tomlの[workspace.package]にversionがない")
old = ver.group(1)
text = text[:sec.start(1) + ver.start(0)] + f'version = "{new}"' + text[sec.start(1) + ver.end(0):]
toml.write_text(text, encoding="utf-8")
lock = pathlib.Path("Cargo.lock")
ltext = lock.read_text(encoding="utf-8")
pat = re.compile(r'(\[\[package\]\]\r?\nname = "[^"]+"\r?\nversion = )"' + re.escape(old) + r'"(?=\r?\n(?!source = ))')
ltext, n = pat.subn(r'\1"' + new + '"', ltext)
if n == 0:
    raise SystemExit("Cargo.lockにワークスペースのクレートの版がない")
lock.write_text(ltext, encoding="utf-8")
print(f"version {old} -> {new} (Cargo.lock: {n} packages)")
EOF

# exeの中のエラー文に手元のパスが残らないよう置き換える(tools/build-exe.shと同じ). QuickJS(C)の__FILE__はCFLAGSで置き換える
CFLAGS_x86_64_pc_windows_gnu="-ffile-prefix-map=$HOME=/home" RUSTFLAGS="--remap-path-prefix=$HOME=/home --remap-path-prefix=$HOME/.cargo/registry/src=/cargo --remap-path-prefix=$PWD=/hikidashi" \
  CARGO_TARGET_DIR="$TARGET" "$CARGO" build --release --locked --target x86_64-pc-windows-gnu -p hikidashi

EXE="$TARGET/x86_64-pc-windows-gnu/release/hikidashi.exe"
grep -q -a "$VER" "$EXE" || { echo "exeに版 $VER が見つからない" >&2; exit 1; }
grep -q -a "$HOME" "$EXE" && echo "警告: exeに手元のパス($HOME)が残っている" >&2
# リリースのZIPと同じ置き方で, 動かすのに要るファイルを全部置く(X57. .github/workflows/build.ymlのpackageと同じ).
# 辞書(GPL)はexeに入れず data/ に置く(K35, K82). マニュアルは docs/manual.html(K46)
mkdir -p "$PREV/bin" "$PREV/data" "$PREV/docs"
cp "$EXE" "$PREV/bin/Hikidashi.exe"
cp data/SKK-JISYO.L data/SKK-JISYO.L-COPYING.txt "$PREV/data/"
# マニュアルの左上と見出しの上の版は, 作った時の`Cargo.toml`(wip/v1は0.2系の版のまま)なので, 試し版の版に差し替えて写す
python3 - "$VER" docs/manual.html "$PREV/docs/manual.html" <<'EOF'
import re, sys
ver, src, dst = sys.argv[1:4]
s = open(src, encoding="utf-8").read()
s, n = re.subn(r'(<p class="(?:nav-group__title|docs-eyebrow)">Hikidashi )[0-9][0-9A-Za-z.\-]*(</p>)', lambda m: m.group(1) + ver + m.group(2), s)
if n == 0:
    raise SystemExit("マニュアルに版の表記が見つからない")
open(dst, "w", encoding="utf-8").write(s)
EOF
cp LICENSE THIRD-PARTY-NOTICES.txt "$PREV/"
# ブラウザーで1つ落とせば済むZIP. 名前は版によらず同じにして, 落とす場所(URL)を変えない. ZIPは1重(K81)
python3 - "$PREV" <<'EOF'
import pathlib, sys, zipfile
root = pathlib.Path(sys.argv[1])
files = ["bin/Hikidashi.exe", "data/SKK-JISYO.L", "data/SKK-JISYO.L-COPYING.txt", "docs/manual.html", "LICENSE", "THIRD-PARTY-NOTICES.txt"]
with zipfile.ZipFile(root / "Hikidashi-v1-preview.zip", "w", zipfile.ZIP_DEFLATED) as z:
    for f in files:
        z.write(root / f, f)
EOF
cd "$PREV"
git add bin/Hikidashi.exe data docs/manual.html LICENSE THIRD-PARTY-NOTICES.txt Hikidashi-v1-preview.zip README.md
# TRAILERがあればcommitメッセージの終わりに足す(AIが作るときの署名など)
git commit -q -m "$VER (wip/v1 $SHORT)" ${TRAILER:+-m "$TRAILER"}
git push -q dev HEAD:v1-preview
echo "pushed $VER (wip/v1 $SHORT) to hikidashi-dev v1-preview"
