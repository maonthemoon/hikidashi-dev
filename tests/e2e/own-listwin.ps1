param([string]$Out)
. (Join-Path $PSScriptRoot "e2e-lib.ps1")
$ErrorActionPreference = "Continue"
New-Item -ItemType Directory -Force $Out | Out-Null
$r = foreach ($p in Get-Process) { try { foreach ($w in [E2E]::Windows($p.Id)) { if ($w.Title -and $w.Width -gt 100) { "{0}|{1}|{2}|{3}|{4}x{5}" -f $p.Id, $p.ProcessName, $p.StartTime.ToString("HH:mm:ss"), $w.Title, $w.Width, $w.Height } } } catch { } }
$r | Set-Content -Encoding UTF8 (Join-Path $Out "windows.txt")
"done" | Set-Content (Join-Path $Out "done.txt")
