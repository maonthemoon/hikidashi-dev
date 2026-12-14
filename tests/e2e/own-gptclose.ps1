# ChatGPT専用のブラウザー(専用のプロフィールのEdgeとChrome)を全部終わらせる
param([string]$Out)
New-Item -ItemType Directory -Force $Out | Out-Null
$ids = @(Get-CimInstance Win32_Process -Filter "Name='msedge.exe' OR Name='chrome.exe'" | Where-Object { $_.CommandLine -match [regex]::Escape("\Hikidashi\ChatGPT\") } | ForEach-Object { $_.ProcessId })
foreach ($id in $ids) { Stop-Process -Id $id -Force -ErrorAction SilentlyContinue }
Start-Sleep 2
$left = @(Get-CimInstance Win32_Process -Filter "Name='msedge.exe' OR Name='chrome.exe'" | Where-Object { $_.CommandLine -match [regex]::Escape("\Hikidashi\ChatGPT\") }).Count
"killed $($ids.Count), left $left" | Set-Content (Join-Path $Out "log.txt")
"done" | Set-Content (Join-Path $Out "done.txt")
