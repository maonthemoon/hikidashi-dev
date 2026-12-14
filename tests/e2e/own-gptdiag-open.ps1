# ChatGPT専用のブラウザーを, 操作の窓口(9333番)付きで開く(送れない原因を調べるため. 2026-12-15)
param([string]$Out)
New-Item -ItemType Directory -Force $Out | Out-Null
Get-CimInstance Win32_Process -Filter "Name='msedge.exe'" | Where-Object { $_.CommandLine -match [regex]::Escape("\Hikidashi\ChatGPT\") } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
Start-Sleep 2
$edge = @("${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe", "$env:ProgramFiles\Microsoft\Edge\Application\msedge.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
$dir = Join-Path $env:LOCALAPPDATA "Hikidashi\ChatGPT\Edge"
Start-Process $edge -ArgumentList "--remote-debugging-port=9333", "--user-data-dir=`"$dir`"", "--no-first-run", "--no-default-browser-check", "https://chatgpt.com/"
"done" | Set-Content (Join-Path $Out "done.txt")
