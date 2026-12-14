# own-check.ps1のワークスペースの確認(W3)で開き直したまま残ったウィンドウを閉じる(2026-12-14の1回だけ. 題で選ぶ)
param([string]$Out)
. (Join-Path $PSScriptRoot "e2e-lib.ps1")
$ErrorActionPreference = "Continue"
New-Item -ItemType Directory -Force $Out | Out-Null
$targets = @(
    @{ Name = "notepad"; Title = "chk-memo.txt - メモ帳" },
    @{ Name = "msedge"; Title = "「明日の会議の議題」の検索結果 - Wikipedia - プロファイル 1 - Microsoft​ Edge" },
    @{ Name = "msedge"; Title = "新しいタブ - プロファイル 1 - Microsoft​ Edge" },
    @{ Name = "explorer"; Title = "エクスプローラー" }
)
$done = @()
foreach ($t in $targets) {
    foreach ($p in Get-Process $t.Name -ErrorAction SilentlyContinue) {
        foreach ($w in [E2E]::Windows($p.Id)) { if ($w.Title -eq $t.Title) { [E2E]::Post($w.Handle, 0x0010) | Out-Null; $done += "$($t.Name): $($w.Title)" } }
    }
}
Start-Sleep -Seconds 2
$done | Set-Content -Encoding UTF8 (Join-Path $Out "closed.txt")
"done" | Set-Content (Join-Path $Out "done.txt")
