# own-checkのGGaで, ふだんのChromeとEdgeのChatGPTに残した書きかけを消す(入力欄を全部選んで消し, 覚え直させてから閉じる)
param([string]$Out)
$env:E2E_SCREENS = $Out
New-Item -ItemType Directory -Force $Out | Out-Null
. (Join-Path $PSScriptRoot "e2e-lib.ps1")
$ErrorActionPreference = "Continue"
$chrome = "C:\Program Files\Google\Chrome\Application\chrome.exe"
$edge = @("${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe", "$env:ProgramFiles\Microsoft\Edge\Application\msedge.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
foreach ($b in @(@("chrome", $chrome), @("msedge", $edge))) {
    $before = @(Get-Process $b[0] -ErrorAction SilentlyContinue | ForEach-Object { [E2E]::Windows($_.Id) } | ForEach-Object { [long]$_.Handle })
    Start-Process $b[1] "--new-window https://chatgpt.com/"
    Start-Sleep -Seconds 14
    $w = Get-Process $b[0] -ErrorAction SilentlyContinue | ForEach-Object { [E2E]::Windows($_.Id) } | Where-Object { $before -notcontains [long]$_.Handle -and $_.Width -gt 300 } | Select-Object -First 1
    if (-not $w) { continue }
    [E2E]::Focus($w.Handle) | Out-Null; Start-Sleep -Milliseconds 600
    [E2E]::Press($VK.Esc); Start-Sleep -Milliseconds 300
    [E2E]::Click($w.X + [int]($w.Width / 2), $w.Y + [int]($w.Height * 0.57), $false); Start-Sleep -Milliseconds 400
    [E2E]::Press($VK.A, $VK.Ctrl); [E2E]::Press(0x2E); Start-Sleep -Seconds 3
    Save-Screen ("消したあと " + $b[0]) | Out-Null
    [E2E]::Post($w.Handle, 0x0010) | Out-Null
    Start-Sleep -Seconds 2
}
"done" | Set-Content (Join-Path $Out "done.txt")
