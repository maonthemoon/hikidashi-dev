#!/bin/sh
# own-check.ps1が自前のPCに書くshare-req.txt(on/off)を2秒ごとに見て, raspiのhk-share-block(share-setup.shが作る)で
# 自前のPCから試しの共有フォルダーへの通信を捨てる/戻す. 済んだらshare-ack.txtに同じ字を書く. run.shが流す間だけ動かす.
# 終わるとき(TERMなど)は, 必ず通信を戻す.
S=$(cd "$(dirname "$0")" && pwd)
cur=""
stop() { sudo -n /usr/local/sbin/hk-share-block off; exit 0; }
trap stop INT TERM HUP
while :; do
    want=$("$S/winps.sh" <<'PS' 2>/dev/null | tr -d '\r' | grep -E '^(on|off)$' | tail -1
$f = "$env:LOCALAPPDATA\hikidashi-own\share-req.txt"; if (Test-Path $f) { (Get-Content $f -Raw).Trim() }
PS
)
    if [ -n "$want" ] && [ "$want" != "$cur" ]; then
        if sudo -n /usr/local/sbin/hk-share-block "$want"; then
            cur="$want"
            echo "share-watch: $want"
            "$S/winps.sh" <<PS >/dev/null 2>&1
[IO.File]::WriteAllText("\$env:LOCALAPPDATA\hikidashi-own\share-ack.txt", "$want")
PS
        fi
    fi
    sleep 2
done
