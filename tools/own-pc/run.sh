#!/bin/sh
# 自前のWindowsのPC(X62)で, tests/e2eのown-*.ps1(v1-e2eのブランチ)をログインしている画面の側で動かし, 結果を持ってくる.
#   tools/own-pc/run.sh <own-tour|own-check> [スクリプトの引数...]   結果は$OWN_WORK(既定~/.cache/hikidashi-own-pc)のruns/<日時>
set -eu
S=$(cd "$(dirname "$0")" && pwd); SRC="${OWN_SRC:-/home/maon/project/work/hikidashi-v1-e2e/tests/e2e}"; W="${OWN_WORK:-$HOME/.cache/hikidashi-own-pc}"
NAME="$1"; shift; ARGS="$*"
. "$HOME/.config/own-pc.env"; KEY="-i $OWN_PC_KEY -o IdentitiesOnly=yes"
H="$OWN_PC"
# 区分SH*(試しの共有フォルダー)を流すときは, 共有の名前とユーザーを渡し, 「届かない」を切り替える見張り(share-watch.sh)を動かす
WPID=""
case "$ARGS" in *SH*)
    ARGS="$ARGS -ShareHost $OWN_SHARE_HOST -ShareName $OWN_SHARE_NAME -ShareUser $OWN_SHARE_USER -SharePass $OWN_SHARE_PASS"
    "$S/share-watch.sh" & WPID=$!
    trap 'kill $WPID 2>/dev/null; wait $WPID 2>/dev/null' EXIT ;;
esac
mkdir -p "$W/up"
for f in e2e-lib.ps1 "$NAME.ps1"; do printf '\357\273\277' | cat - "$SRC/$f" > "$W/up/$f"; done
scp -q $KEY "$W/up/e2e-lib.ps1" "$W/up/$NAME.ps1" $H:hikidashi-v1/tools/
TAG=$(date +%Y%m%d-%H%M%S)
"$S/winps.sh" <<PS | grep -v CLIXML
\$t = "\$env:USERPROFILE\hikidashi-v1\tools"
\$out = "\$env:LOCALAPPDATA\hikidashi-own\runs\\$TAG"
\$me = [Security.Principal.WindowsIdentity]::GetCurrent().Name
\$a = New-ScheduledTaskAction -Execute "powershell.exe" -Argument "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -Command \`"& '\$t\\$NAME.ps1' $ARGS -Out '\$out' *> '\$t\\$NAME-$TAG.log'\`"" -WorkingDirectory \$t
\$p = New-ScheduledTaskPrincipal -UserId \$me -LogonType Interactive -RunLevel Limited
\$s = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit (New-TimeSpan -Hours 1) -MultipleInstances IgnoreNew
Register-ScheduledTask -TaskName hk-own -Action \$a -Principal \$p -Settings \$s -Force | Out-Null
Start-ScheduledTask -TaskName hk-own
"started $NAME $TAG"
PS
# 終わるまで待つ(done.txt)
i=0
until "$S/winps.sh" <<PS 2>/dev/null | grep -q yes
if (Test-Path "\$env:LOCALAPPDATA\hikidashi-own\runs\\$TAG\done.txt") { "yes" } elseif ((Get-ScheduledTask -TaskName hk-own).State -ne "Running" -and $i -gt 3) { "yes" } else { "no" }
PS
do i=$((i+1)); [ $i -gt 120 ] && { echo timeout; break; }; sleep 15; done
mkdir -p "$W/runs"
scp -q -r $KEY "$H:AppData/Local/hikidashi-own/runs/$TAG" "$W/runs/" || true
scp -q $KEY "$H:hikidashi-v1/tools/$NAME-$TAG.log" "$W/runs/$TAG/" || true
echo "$W/runs/$TAG"
