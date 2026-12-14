# デスクトップだけのときにホットキーで出した窓が前に出るかを見る(2026-12-15. own-checkで前に出なかった)
param([string]$Out, [string]$Exe = (Join-Path $env:USERPROFILE "hikidashi-v1\bin\Hikidashi.exe"))
New-Item -ItemType Directory -Force $Out | Out-Null
$env:E2E_SCREENS = $Out
. (Join-Path $PSScriptRoot "e2e-lib.ps1")
$ErrorActionPreference = "Continue"
Add-Type -Namespace FG -Name W -MemberDefinition '[DllImport("user32.dll")] public static extern System.IntPtr GetForegroundWindow(); [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(System.IntPtr h, out uint p); [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassName(System.IntPtr h, System.Text.StringBuilder s, int n);'
function Fg { $h = [FG.W]::GetForegroundWindow(); $p = 0; [FG.W]::GetWindowThreadProcessId($h, [ref]$p) | Out-Null; $sb = New-Object Text.StringBuilder 256; [FG.W]::GetClassName($h, $sb, 256) | Out-Null; "fg=" + (Get-Process -Id $p -ErrorAction SilentlyContinue).ProcessName + " class=" + $sb }
$r = @()
$exePath = (Resolve-Path $Exe).Path
Get-Process Hikidashi -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exePath } | Stop-Process -Force
Start-Sleep 1
$p = Start-Process $exePath -ArgumentList "--autostart" -PassThru
Start-Sleep 6
$r += "after start (--autostart): " + (Fg) + " launcher=" + ((@([E2E]::Windows($p.Id)) | ForEach-Object { $_.ToString() }) -join ' ; ')
$r += "after start: " + (Fg)
# デスクトップをクリックして, デスクトップを前にする
[E2E]::Click(900, 700, $false); Start-Sleep -Milliseconds 800
$r += "after desktop click: " + (Fg)
[E2E]::Press($VK.F12, $VK.Ctrl); Start-Sleep -Milliseconds 1500
$r += "after hotkey 1: " + (Fg) + " launcher=" + ((@([E2E]::Windows($p.Id)) | ForEach-Object { $_.ToString() }) -join ' ; ')
Save-Screen "after hotkey 1" | Out-Null
[E2E]::Type("abc"); Start-Sleep -Milliseconds 600
[E2E]::Press($VK.F12, $VK.Ctrl); Start-Sleep -Milliseconds 1500
$r += "after hotkey 1b: " + (Fg) + " launcher=" + ((@([E2E]::Windows($p.Id)) | ForEach-Object { $_.ToString() }) -join ' ; ')
Save-Screen "after hotkey 1b" | Out-Null
$r += "typed abc"
Save-Screen "after typing" | Out-Null
[E2E]::Press($VK.Esc); Start-Sleep -Milliseconds 600
# タスクバーをクリックしてから
[E2E]::Click(1200, 1170, $false); Start-Sleep -Milliseconds 800
$r += "after taskbar click: " + (Fg)
[E2E]::Press($VK.F12, $VK.Ctrl); Start-Sleep -Milliseconds 1500
$r += "after hotkey 2: " + (Fg)
[E2E]::Press($VK.Esc)
$p | Stop-Process -Force
$r | Set-Content -Encoding UTF8 (Join-Path $Out "fg.txt")
"done" | Set-Content (Join-Path $Out "done.txt")
