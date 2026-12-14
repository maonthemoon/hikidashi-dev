# ChatGPT専用のブラウザーのプロセスと, 窓口の番号, 窓を一覧にする(終わらせない)
param([string]$Out)
. (Join-Path $PSScriptRoot "e2e-lib.ps1")
$ErrorActionPreference = "Continue"
New-Item -ItemType Directory -Force $Out | Out-Null
$r = @()
foreach ($p in Get-CimInstance Win32_Process -Filter "Name='msedge.exe'") {
    if ($p.CommandLine -notmatch [regex]::Escape("\Hikidashi\ChatGPT\")) { continue }
    $port = [regex]::Match($p.CommandLine, 'remote-debugging-port=(\d+)').Groups[1].Value
    $type = [regex]::Match($p.CommandLine, '--type=(\S+)').Groups[1].Value
    $wins = @([E2E]::Windows([int]$p.ProcessId) | ForEach-Object { $_.Title }) -join ' | '
    $r += "pid=$($p.ProcessId) parent=$($p.ParentProcessId) type=$type port=$port start=$($p.CreationDate) wins=$wins"
}
$pf = Get-ChildItem (Join-Path $env:LOCALAPPDATA "Hikidashi\ChatGPT\Edge") -Filter "*port*" -ErrorAction SilentlyContinue | ForEach-Object { $_.Name + "=" + (Get-Content $_.FullName -Raw) }
$r += "port file: $pf"
$r += "DevToolsActivePort: " + (Get-Content (Join-Path $env:LOCALAPPDATA "Hikidashi\ChatGPT\Edge\DevToolsActivePort") -ErrorAction SilentlyContinue | Select-Object -First 1)
$r | Set-Content -Encoding UTF8 (Join-Path $Out "ps.txt")
"done" | Set-Content (Join-Path $Out "done.txt")
