# ChatGPT専用のブラウザー(試し版と同じプロフィール)を, ログインのためだけに開く(own-checkの区分Gの前に1回)
param([string]$Out)
New-Item -ItemType Directory -Force $Out | Out-Null
$edge = @("${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe", "$env:ProgramFiles\Microsoft\Edge\Application\msedge.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
$dir = Join-Path $env:LOCALAPPDATA "Hikidashi\ChatGPT\Edge"
New-Item -ItemType Directory -Force $dir | Out-Null
Start-Process $edge -ArgumentList "--user-data-dir=`"$dir`"", "--no-first-run", "--no-default-browser-check", "https://chatgpt.com/"
"started $edge $dir" | Set-Content (Join-Path $Out "log.txt")
"done" | Set-Content (Join-Path $Out "done.txt")
