# ふだんのChromeとEdgeでChatGPTを新しく開き, 入力欄に専用のブラウザーの書きかけが出るかを撮る(2026-12-15)
param([string]$Out)
$env:E2E_SCREENS = $Out
New-Item -ItemType Directory -Force $Out | Out-Null
. (Join-Path $PSScriptRoot "e2e-lib.ps1")
$ErrorActionPreference = "Continue"
$chrome = "C:\Program Files\Google\Chrome\Application\chrome.exe"
$edge = @("${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe", "$env:ProgramFiles\Microsoft\Edge\Application\msedge.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
$log = @()
foreach ($b in @(@("chrome", $chrome), @("msedge", $edge))) {
    $before = @(Get-Process $b[0] -ErrorAction SilentlyContinue | ForEach-Object { [E2E]::Windows($_.Id) } | ForEach-Object { [long]$_.Handle })
    Start-Process $b[1] "--new-window https://chatgpt.com/"
    Start-Sleep -Seconds 14
    $w = Get-Process $b[0] -ErrorAction SilentlyContinue | ForEach-Object { [E2E]::Windows($_.Id) } | Where-Object { $before -notcontains [long]$_.Handle -and $_.Width -gt 300 } | Select-Object -First 1
    if ($w) {
        [E2E]::Focus($w.Handle) | Out-Null; Start-Sleep -Milliseconds 800
        Save-Screen ("ふだんの" + $b[0]) | Out-Null
        $log += "$($b[0]): $($w.Title)"
        [E2E]::Post($w.Handle, 0x0010) | Out-Null
        Start-Sleep -Seconds 2
    } else { $log += "$($b[0]): no new window" }
}
$log | Set-Content -Encoding UTF8 (Join-Path $Out "log.txt")
"done" | Set-Content (Join-Path $Out "done.txt")
