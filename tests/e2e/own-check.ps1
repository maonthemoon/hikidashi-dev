# 自前のWindowsのPCで, v1の確認(最新)の項目のうち会社の環境に頼らないものを確かめる(X62).
# ログで判定できるものはCheckし, 見た目は画像(Hikidashiのウィンドウの周り)を司令塔が見る.
# 触るのは, 作業用のフォルダー(%USERPROFILE%\sandbox\hikidashi)と試し版の設定(%APPDATA%\Hikidashi-v1)だけ.
# 試し版の設定は始めに控えを取り, 終わったら戻す. いつものHikidashi(v0.2系)は起動するだけで, 設定は書かない.
# 開いたメモ帳, エクスプローラー, Chromeのウィンドウは, このスクリプトが開いたものだけを閉じる.
# PowerShell 5.1で動かす. タスクスケジューラーで, ログインしている画面の側に起動させる.
param(
    [string]$Cases = "P,K,E,T,F,A,D,L,S,W,C,N",
    [string]$Exe = (Join-Path $env:USERPROFILE "hikidashi-v1\bin\Hikidashi.exe"),
    # いつものHikidashi(v0.2系)のexe. 自動起動の登録のexeがないときに使う(例: sandbox\hikidashi\v02\bin\Hikidashi.exe)
    [string]$V0Path = "",
    [string]$Out = (Join-Path $env:USERPROFILE ("hikidashi-v1\check\" + (Get-Date -Format "yyyyMMdd-HHmmss")))
)

New-Item -ItemType Directory -Force -Path $Out | Out-Null
$env:E2E_SCREENS = $Out
. (Join-Path $PSScriptRoot "e2e-lib.ps1")
$ErrorActionPreference = "Continue"
[Console]::OutputEncoding = [Text.Encoding]::UTF8

$sb = Join-Path $env:USERPROFILE "sandbox\hikidashi"
$cfgDir = Join-Path $env:APPDATA "Hikidashi-v1"
$cfg = Join-Path $cfgDir "config.toml"
$log = Join-Path $cfgDir "hikidashi.log"
$extDir = Join-Path $cfgDir "extensions"
$scriptDir = Join-Path $cfgDir "scripts"
$dictDir = Join-Path $extDir "dict"
$utf8 = New-Object System.Text.UTF8Encoding $false
$utf8Bom = New-Object System.Text.UTF8Encoding $true
$exePath = (Resolve-Path $Exe).Path
$want = @($Cases -split '[,\s]+' | Where-Object { $_ })
function Want([string]$c) { $want -contains $c }

# Hikidashiが書いている最中や作り直している最中でも読めるよう, 共有で開き, 断られたらやり直す
function Get-Log {
    for ($i = 0; $i -lt 10; $i++) {
        try {
            if (-not (Test-Path $log)) { return "" }
            $fs = New-Object IO.FileStream($log, [IO.FileMode]::Open, [IO.FileAccess]::Read, ([IO.FileShare]::ReadWrite -bor [IO.FileShare]::Delete))
            try { $sr = New-Object IO.StreamReader($fs, [Text.Encoding]::UTF8); return $sr.ReadToEnd() } finally { $fs.Dispose() }
        } catch { Start-Sleep -Milliseconds 100 }
    }
    ""
}
function Get-LogSince([int]$n) { $l = Get-Log; if ($l.Length -gt $n) { $l.Substring($n) } else { "" } }
function Get-Launcher { Get-AppWindows | Where-Object { $_.Width -ge 300 -and $_.ClassName -ne "tooltips_class32" -and $_.Title -notlike "*settings*" -and $_.Title -notlike "*設定*" -and $_.Title -notlike "*mode buttons*" } | Select-Object -First 1 }
function Get-Settings { Get-AppWindows | Where-Object { $_.Width -ge 500 -and $_.Height -ge 400 } | Select-Object -First 1 }
function Write-Text([string]$Path, [string]$Text, $Enc = $utf8) { New-Item -ItemType Directory -Force -Path (Split-Path $Path) | Out-Null; [IO.File]::WriteAllText($Path, $Text, $Enc) }

# 指定したプロセス(既定は試し版)のウィンドウを全部囲む範囲だけを撮る
function Save-Shot([string]$Name, [int[]]$Pids = @()) {
    if ($Pids.Count -eq 0 -and $script:E2EProc) { $Pids = @($script:E2EProc.Id) }
    $ws = @($Pids | ForEach-Object { [E2E]::Windows($_) } | Where-Object { $_.Width -gt 40 -and $_.Height -gt 20 })
    if ($ws.Count -eq 0) { return (Save-Screen $Name) }
    $v = [E2E]::VirtualScreen(); $m = 24
    $x1 = [Math]::Max($v[0], ($ws | ForEach-Object { $_.X } | Measure-Object -Minimum).Minimum - $m)
    $y1 = [Math]::Max($v[1], ($ws | ForEach-Object { $_.Y } | Measure-Object -Minimum).Minimum - $m)
    $x2 = [Math]::Min($v[0] + $v[2], ($ws | ForEach-Object { $_.X + $_.Width } | Measure-Object -Maximum).Maximum + $m)
    $y2 = [Math]::Min($v[1] + $v[3], ($ws | ForEach-Object { $_.Y + $_.Height } | Measure-Object -Maximum).Maximum + $m)
    $script:E2EShotNo++
    $path = Join-Path $Out ("{0:D2}_{1}.png" -f $script:E2EShotNo, ($Name -replace '[\\/:*?"<>|\s]', '_'))
    $bmp = New-Object System.Drawing.Bitmap ([int]($x2 - $x1)), ([int]($y2 - $y1))
    try {
        $g = [System.Drawing.Graphics]::FromImage($bmp)
        try { $g.CopyFromScreen([int]$x1, [int]$y1, 0, 0, $bmp.Size) } finally { $g.Dispose() }
        $bmp.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
    } finally { $bmp.Dispose() }
    return $path
}
function Open-Launcher {
    for ($i = 0; $i -lt 4; $i++) {
        $l = Get-Launcher
        if ($l -and $l.Foreground) { return $true }
        # 出ているのに前に出ていない(流しているスクリプトの見えない窓が前にあるとき)は, 入力欄をクリックして前に出す
        if ($l) { [E2E]::Click($l.X + 500, $l.Y + 40, $false); if (Wait-Until { $w = Get-Launcher; $w -and $w.Foreground } 1000) { return $true } }
        [E2E]::Press($VK.F12, $VK.Ctrl)
        Wait-Until { $w = Get-Launcher; $w -and $w.Foreground } 2000 | Out-Null
    }
    $l = Get-Launcher
    return [bool]($l -and $l.Foreground)
}
function Close-Launcher { for ($i = 0; $i -lt 3 -and (Get-Launcher); $i++) { [E2E]::Press($VK.Esc); Wait-Until { -not (Get-Launcher) } 400 | Out-Null } }
function Clear-Input { [E2E]::Press($VK.A, $VK.Ctrl); [E2E]::Press($VK.Back); Start-Sleep -Milliseconds 200 }
function Wait-LogQuiet([int]$Ms, [int]$Quiet = 300) {
    $sw = [Diagnostics.Stopwatch]::StartNew()
    $size = { $f = Get-Item $log -ErrorAction SilentlyContinue; if ($f) { $f.Length } else { 0 } }
    $len = & $size; $since = 0
    while ($sw.ElapsedMilliseconds -lt $Ms) {
        Start-Sleep -Milliseconds 50
        $l = & $size
        if ($l -ne $len) { $len = $l; $since = $sw.ElapsedMilliseconds }
        elseif ($sw.ElapsedMilliseconds - $since -ge $Quiet) { return }
    }
}
function Get-LastSearch([int]$n) { ((Get-LogSince $n) -split "`n") | Where-Object { $_ -match 'search: "' } | Select-Object -Last 1 }
# 入力を空にして打ち, 検索のログが落ち着くまで待って, 最後のsearch:の行を返す
function Search-Text([string]$Text, [int]$Ms = 2500) {
    Clear-Input; [E2E]::Press($VK.Back); Start-Sleep -Milliseconds 200
    $n = (Get-Log).Length
    [E2E]::Type($Text)
    Wait-Until { (Get-LogSince $n) -match 'search: "' } $Ms | Out-Null
    Wait-LogQuiet 1500 400
    $last = Get-LastSearch $n
    Write-Host "  $Text -> $last"
    return $last
}
function Get-MenuAfter([int]$n) {
    Wait-Until { (Get-LogSince $n) -match "(?m)^\d+ menu: " } 3000 | Out-Null
    Start-Sleep -Milliseconds 300
    $m = ([regex]::Match((Get-LogSince $n), '(?m)(?<=^\d+ )menu: [^\r\n]*')).Value
    Write-Host "  $m"
    return $m
}
function Select-MenuItem([string]$Line, [string]$Title) {
    $items = ([regex]::Match($Line, 'items=(.*)$')).Groups[1].Value -split ' \| '
    $i = [array]::IndexOf($items, $Title)
    if ($i -lt 0) { return $false }
    for ($k = 0; $k -lt $i; $k++) { [E2E]::Press($VK.Down); Start-Sleep -Milliseconds 120 }
    Start-Sleep -Milliseconds 300
    return $true
}
function Find-Child($Win, [string]$Pattern, [string]$Class = "") {
    if (-not $Win) { return $null }
    @([E2E]::VisibleChildren($Win.Handle) | Where-Object { ($Class -eq "" -or $_.ClassName -eq $Class) -and $_.Title -match $Pattern }) | Select-Object -First 1
}
# 画面の右下(Windowsの通知が出る所)だけを撮る
function Save-Corner([string]$Name) {
    $v = [E2E]::VirtualScreen(); $w = 720; $h = 420
    $script:E2EShotNo++
    $path = Join-Path $Out ("{0:D2}_{1}.png" -f $script:E2EShotNo, ($Name -replace '[\\/:*?"<>|\s]', '_'))
    $bmp = New-Object System.Drawing.Bitmap $w, $h
    try { $g = [System.Drawing.Graphics]::FromImage($bmp); try { $g.CopyFromScreen($v[0] + $v[2] - $w, $v[1] + $v[3] - $h, 0, 0, $bmp.Size) } finally { $g.Dispose() }; $bmp.Save($path, [System.Drawing.Imaging.ImageFormat]::Png) } finally { $bmp.Dispose() }
    return $path
}
# クリップボードはほかのアプリ(試し版の履歴など)が読んでいると断られるので, やり直す
function Set-Clip([string]$Value = $null, [string]$Path = $null) {
    for ($i = 0; $i -lt 10; $i++) {
        try { if ($Path) { Set-Clipboard -Path $Path -ErrorAction Stop } else { Set-Clipboard -Value $Value -ErrorAction Stop }; return } catch { Start-Sleep -Milliseconds 200 }
    }
    throw "クリップボードに書けない"
}
function Get-Clip { for ($i = 0; $i -lt 10; $i++) { try { return (Get-Clipboard -Raw -ErrorAction Stop) } catch { Start-Sleep -Milliseconds 200 } }; "" }
# 区分を1つ流す. 失敗しても残りの区分は続ける
function Run-Section([string]$Name, [scriptblock]$Body) {
    if (-not (Want $Name)) { return }
    Write-Host "===== $Name"
    try { & $Body } catch { Check "$Name 例外: $_" $false; Write-Host $_.ScriptStackTrace }
    Set-ImeOff; Close-Settings; Close-Launcher
}
function Click-Child($c) { [E2E]::Click([int]($c.X + $c.Width / 2), [int]($c.Y + $c.Height / 2), $false) }
# 試し版の設定を書き換え, 読み直すのを待つ
function Set-Config([string]$Text) {
    $n = (Get-Log).Length
    [IO.File]::WriteAllText($cfg, $Text, $utf8)
    Wait-Until { (Get-LogSince $n) -match " config" } 6000 | Out-Null
    Wait-LogQuiet 2500 600
}
function Add-ConfigText([string]$Extra) { Set-Config ((([IO.File]::ReadAllText($cfg)).TrimEnd()) + "`n`n" + $Extra.Trim() + "`n") }
function Open-Settings {
    if (-not (Open-Launcher)) { return $null }
    Search-Text "hikidashi settings" | Out-Null
    [E2E]::Press($VK.Enter)
    if (-not (Wait-Until { [bool](Get-Settings) } 6000)) { return $null }
    Start-Sleep -Milliseconds 800
    return (Get-Settings)
}
# 設定画面の左の区分を上からi番目にする(1: General ... 7: Web, 8: Aliases, 9: Extensions)
function Open-SettingsPage([int]$Index) {
    $w = Get-Settings
    if (-not $w) { $w = Open-Settings }
    if (-not $w) { return $null }
    [E2E]::Click($w.X + 60, $w.Y + 70, $false); Start-Sleep -Milliseconds 300
    [E2E]::Press(0x24)
    for ($i = 1; $i -lt $Index; $i++) { [E2E]::Press($VK.Down); Start-Sleep -Milliseconds 120 }
    Start-Sleep -Milliseconds 900
    return (Get-Settings)
}
function Close-Settings { if (Get-Settings) { [E2E]::Press($VK.F4, $VK.Alt); Wait-Until { -not (Get-Settings) } 3000 | Out-Null } }
if (-not ("ImeKey" -as [type])) {
    Add-Type -TypeDefinition @"
using System; using System.Runtime.InteropServices; using System.Text;
public static class ImeKey {
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern IntPtr LoadKeyboardLayout(string id, uint flags);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr SendMessage(IntPtr h, uint msg, IntPtr w, StringBuilder l);
    [DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowEx(IntPtr p, IntPtr a, string cls, string title);
    public static string TextOf(IntPtr h) {
        int n = (int)SendMessage(h, 0x000E, IntPtr.Zero, IntPtr.Zero);
        var sb = new StringBuilder(n + 2); SendMessage(h, 0x000D, (IntPtr)(n + 1), sb); return sb.ToString();
    }
}
"@
}
function Set-ImeOn {
    $hkl = [ImeKey]::LoadKeyboardLayout("00000411", 1)
    [ImeKey]::PostMessage([ImeKey]::GetForegroundWindow(), 0x50, [IntPtr]::Zero, $hkl) | Out-Null
    Start-Sleep -Milliseconds 500
    [E2E]::Press(0x16); Start-Sleep -Milliseconds 500
}
function Set-ImeOff { [E2E]::Press(0x1A); Start-Sleep -Milliseconds 300 }
function Type-Keys([string]$Letters) { foreach ($k in $Letters.ToUpper().ToCharArray()) { if ($k -eq ' ') { [E2E]::Press($VK.Space) } else { [E2E]::Press([byte][char]$k) }; Start-Sleep -Milliseconds 110 } }
# このスクリプトが開いたプロセスを覚えて, 最後に閉じる
$script:Opened = @()
function Start-Mine([string]$File, [string[]]$ArgList = @()) {
    $p = if ($ArgList.Count) { Start-Process $File -ArgumentList $ArgList -PassThru } else { Start-Process $File -PassThru }
    $script:Opened += $p
    Start-Sleep -Milliseconds 1500
    return $p
}
function Get-TopWindows { $r = @(); foreach ($p in Get-Process) { try { $r += [E2E]::Windows($p.Id) | Where-Object { $_.Title } | ForEach-Object { [pscustomobject]@{ Pid = $p.Id; Name = $p.ProcessName; Win = $_ } } } catch { } }; $r }
function Close-Window($w) { [E2E]::Post($w.Handle, 0x0010) | Out-Null } # WM_CLOSE
# WSLのLinux(作業用のフォルダーに入れたWSL1のAlpine. 2026-12-16). なければT4, A1は見ない
$script:WslDistro = "HikidashiAlpine"
function Invoke-Wsl([string[]]$ArgList) {
    $o = Join-Path $env:TEMP "own-wsl-out.txt"
    $p = Start-Process wsl.exe -ArgumentList $ArgList -NoNewWindow -Wait -PassThru -RedirectStandardOutput $o
    return @{ Exit = $p.ExitCode; Text = [IO.File]::ReadAllText($o, [Text.Encoding]::UTF8) }
}
$script:HasWsl = ((Invoke-Wsl @("-d", $script:WslDistro, "--", "true")).Exit -eq 0)
# ExcelをCOMで動かす(Store版のExcelは%APPDATA%への保存を別の場所へ移すので, 保存は作業用のフォルダーにする)
$script:HasExcel = [bool][type]::GetTypeFromProgID("Excel.Application")
# 始めからあったExcelを覚え, 最後にこのスクリプトが開いたExcelだけを終わらせる(残ったExcelの「ファイルを開く」画面がキー入力を取り, 次の回が全部落ちた. 2026-12-21)
$script:ExcelBefore = @(Get-Process EXCEL -ErrorAction SilentlyContinue | ForEach-Object { $_.Id })
function Save-WithExcel([string]$Path, [int]$Format, [object[][]]$Rows) {
    $xl = New-Object -ComObject Excel.Application
    try {
        $xl.DisplayAlerts = $false
        $wb = $xl.Workbooks.Add(); $ws = $wb.Worksheets.Item(1)
        for ($r = 0; $r -lt $Rows.Count; $r++) { for ($c = 0; $c -lt $Rows[$r].Count; $c++) { $ws.Cells.Item($r + 1, $c + 1).Value2 = [string]$Rows[$r][$c] } }
        if (Test-Path $Path) { Remove-Item $Path -Force }
        $wb.SaveAs($Path, $Format); $wb.Close($false)
    } finally { $xl.Quit(); [Runtime.InteropServices.Marshal]::ReleaseComObject($xl) | Out-Null; [GC]::Collect(); [GC]::WaitForPendingFinalizers() }
    Start-Sleep -Milliseconds 1500
    Get-Process EXCEL -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowTitle -eq "" } | Stop-Process -Force -ErrorAction SilentlyContinue
}

# --- 作業用のフォルダーのファイル
$files = @(
    "chk-会議資料\定例会議_議事録_2026-12.txt",
    "chk-会議資料\定例会議_議事録_2026-11.txt",
    "chk-見積\見積書_A社_2026-12.txt",
    "chk-folder\one.txt", "chk-folder\two.txt", "chk-folder\three.txt",
    "chk-memo.txt"
)
foreach ($f in $files) { Write-Text (Join-Path $sb $f) "hikidashi own-check" }
Write-Text (Join-Path $sb "chk-page.html") "<!doctype html><title>chk page</title><p>hikidashi own-check</p>"

# --- 試し版の設定の控え
$backup = Join-Path $sb ("backup-v1-" + (Get-Date -Format "yyyyMMdd-HHmmss"))
Get-Process Hikidashi -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exePath } | Stop-Process -Force
Start-Sleep -Milliseconds 800
$hadCfg = Test-Path $cfgDir
if ($hadCfg) { robocopy $cfgDir $backup /MIR /NFL /NDL /NJH /NJS /NP | Out-Null; "backup: $backup" }

# いつものHikidashi(v0.2系)
$v0Exe = $null
$run = (Get-ItemProperty "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run" -ErrorAction SilentlyContinue).Hikidashi
if ($run -and $run -match '^"([^"]+)"') { $v0Exe = $Matches[1] }
if ($v0Exe -and -not (Test-Path $v0Exe)) { "v0: 自動起動の登録はあるがexeがない: $v0Exe"; $v0Exe = $null }
# PowerShellは変数名の大文字と小文字を区別しないので, 引数は$v0Exeと別の名前にする($V0Exeにしたら上書きされて消えた. 2026-12-21)
if (-not $v0Exe -and $V0Path -and (Test-Path $V0Path)) { $v0Exe = (Resolve-Path $V0Path).Path }
# いつものHikidashiの設定(%APPDATA%\Hikidashi)も控え, 終わったら戻す(v0.2系を起動すると履歴やログを書くため)
$v0CfgDir = Join-Path $env:APPDATA "Hikidashi"
$v0Backup = Join-Path $sb ("backup-v0-" + (Get-Date -Format "yyyyMMdd-HHmmss"))
$hadV0Cfg = Test-Path $v0CfgDir
if ($hadV0Cfg) { robocopy $v0CfgDir $v0Backup /MIR /NFL /NDL /NJH /NJS /NP | Out-Null; "backup v0: $v0Backup" }
$v0Started = $null
function Get-V0 { Get-Process Hikidashi -ErrorAction SilentlyContinue | Where-Object { $_.Path -and $_.Path -ne $exePath } | Select-Object -First 1 }
# state.txtのホットキー(例: Alt+Space)を押す
$v0Hotkey = ""
$st = Join-Path $env:APPDATA "Hikidashi\state.txt"
if (Test-Path $st) { $m = [regex]::Match([IO.File]::ReadAllText($st), '(?m)^hotkey\s*=\s*"?([^"\r\n]+)'); if ($m.Success) { $v0Hotkey = $m.Groups[1].Value.Trim() } }
"v0: $v0Exe hotkey=$v0Hotkey"
function Press-Hotkey([string]$Spec) {
    $mods = @(); $key = 0
    foreach ($p in $Spec -split '\+') {
        switch -regex ($p.Trim()) {
            '^Ctrl$' { $mods += $VK.Ctrl } '^Alt$' { $mods += $VK.Alt } '^Shift$' { $mods += $VK.Shift } '^Win$' { $mods += [byte]0x5B }
            '^Space$' { $key = $VK.Space } '^F(\d+)$' { $key = [byte](0x6F + [int]$Matches[1]) } '^[A-Z0-9]$' { $key = [byte][char]$p.Trim() }
        }
    }
    if ($key) { [E2E]::Press([byte]$key, [byte[]]$mods) }
}

function Start-Preview {
    Start-App $exePath -Ms 2500 | Out-Null
    Wait-Until { (Get-Log) -match "user index:" } 60000 | Out-Null
    Start-Sleep -Milliseconds 1000
}

try {
    # ===== P: 初めての起動と, いつものHikidashiと並べて動かす(X43)
    if (Want "P") {
        if ($v0Exe -and -not (Get-V0)) { $v0Started = Start-Process $v0Exe -PassThru; Start-Sleep -Seconds 4 }
        $v0 = Get-V0
        Check "P0 いつものHikidashiが動いている" ([bool]$v0)
        Remove-Item $cfgDir -Recurse -Force -ErrorAction SilentlyContinue
        Start-App $exePath -Ms 2500 | Out-Null
        Wait-Until { [bool](Get-Launcher) } 15000 | Out-Null
        Start-Sleep -Milliseconds 1000
        Save-Shot "P1a 初めての起動(ホットキーを聞く)" | Out-Null
        $l = Get-Launcher
        if ($l -and -not $l.Foreground) { [E2E]::Click($l.X + 400, $l.Y + 30, $false); Start-Sleep -Milliseconds 500 }
        $n = (Get-Log).Length
        # いつものHikidashiが動いていると, そのホットキーはいつものHikidashiに届き, 試し版の画面が隠れてホットキーが決まらない(2026-12-21に見つけた. 直すかは相談中).
        # ほかの区分を見るため, いつものHikidashiが動いているときは押さない
        if ($v0Hotkey -and -not (Get-V0)) {
            Press-Hotkey $v0Hotkey; Start-Sleep -Milliseconds 1200; Save-Screen "P1b いつものホットキーを押した(画面全体)" | Out-Null
            # いつものHikidashiが動いていれば, そのウィンドウが前に出る. 閉じてから, 試し版のホットキーを聞く画面をクリックして前に出す
            # (閉じずにCtrl+F12を押すと, いつものHikidashiに入り, 試し版のホットキーが決まらなかった. 2026-12-21)
            if (Get-V0) { [E2E]::Press($VK.Esc); Start-Sleep -Milliseconds 600 }
            $l = Get-Launcher
            if ($l) { [E2E]::Click($l.X + 400, $l.Y + 30, $false); Start-Sleep -Milliseconds 500 }
        }
        [E2E]::Press($VK.F12, $VK.Ctrl); Start-Sleep -Milliseconds 1500
        Save-Shot "P1c Ctrl+F12を押した(自動起動を聞く)" | Out-Null
        $box = Get-AppWindows | Where-Object { $_.ClassName -eq "#32770" } | Select-Object -First 1
        if ($box) { [E2E]::Press($VK.N); Start-Sleep -Milliseconds 800 }
        Check "P1 試し版はv0.2系の設定と拡張を写す" ((Get-Log) -match "copied|copy")
        Write-Host ("  " + ((((Get-Log) -split "`n") | Where-Object { $_ -match "copied|copy|hotkey" } | Select-Object -First 6) -join " / "))
        if (Get-Launcher) { [E2E]::Press($VK.F12, $VK.Ctrl); Wait-Until { -not (Get-Launcher) } 3000 | Out-Null }
        Wait-Until { (Get-Log) -match "user index:" } 60000 | Out-Null
        Start-Sleep -Milliseconds 1500
        # 以後のために, 検索のログを書く
        Add-ConfigText "[debug]`nsearch_log = true"
        # P2: 選んだ文字で開くキーがいつものと重なっている知らせ
        if (Open-Launcher) { Clear-Input; Start-Sleep -Milliseconds 600; Save-Shot "P2 試し版を開いた(一番下の行)" | Out-Null }
        Check "P2 選んだ文字で開くキーの重なりをログに書く" ((Get-Log) -match "(?i)selection hotkey")
        Close-Launcher
        # P3: メモ帳で選んで Ctrl+Alt+Space → いつものHikidashiが開く
        $np = Start-Mine "notepad.exe"
        [E2E]::Type("hikidashi own-check selection"); [E2E]::Press($VK.A, $VK.Ctrl); Start-Sleep -Milliseconds 300
        [E2E]::Press($VK.Space, $VK.Ctrl, $VK.Alt); Start-Sleep -Milliseconds 1800
        $v0 = Get-V0
        if ($v0) { Save-Shot "P3 選んだ文字で開いた(いつものHikidashi)" @($v0.Id) | Out-Null }
        Check "P3 試し版は開かない" (-not (Get-Launcher))
        [E2E]::Press($VK.Esc); Start-Sleep -Milliseconds 500
        # P4: 試し版の選んだ文字で開くキーを外す(設定画面のClearと同じ設定)
        $t = [IO.File]::ReadAllText($cfg)
        $t = if ($t -match '(?m)^\[hotkeys\]') { if ($t -match '(?m)^\s*selection\s*=') { [regex]::Replace($t, '(?m)^\s*selection\s*=.*$', 'selection = ""') } else { [regex]::Replace($t, '(?m)^\[hotkeys\][ \t\r]*$', "[hotkeys]`nselection = `"`"") } } else { $t.TrimEnd() + "`n`n[hotkeys]`nselection = `"`"`n" }
        Set-Config $t
        if (Open-Launcher) { Clear-Input; Start-Sleep -Milliseconds 600; Save-Shot "P4 キーを外したあと(一番下の行)" | Out-Null }
        Close-Launcher
        if ($np -and -not $np.HasExited) { $np | Stop-Process -Force }
        # P5: いつものHikidashiと同じものが出るか(入力の履歴の新しい3つで比べる)
        $hist = Join-Path $env:APPDATA "Hikidashi\history.txt"
        $qs = if (Test-Path $hist) { @([IO.File]::ReadAllLines($hist) | Where-Object { $_.Trim() -and $_.Length -lt 40 } | Select-Object -Last 3) } else { @() }
        $qs += "snap "
        foreach ($q in $qs) {
            $v0 = Get-V0
            if ($v0 -and $v0Hotkey) {
                Press-Hotkey $v0Hotkey; Start-Sleep -Milliseconds 800
                [E2E]::Press($VK.A, $VK.Ctrl); [E2E]::Type($q); Start-Sleep -Milliseconds 1500
                Save-Shot "P5 いつもの $q" @($v0.Id) | Out-Null
                [E2E]::Press($VK.Esc); Start-Sleep -Milliseconds 500
            }
            if (Open-Launcher) { Search-Text $q | Out-Null; Save-Shot "P5 試し版 $q" | Out-Null }
            Close-Launcher
        }
    } else {
        Start-Preview
        Add-ConfigText "[debug]`nsearch_log = true"
    }
    if (-not (Get-Process -Id $script:E2EProc.Id -ErrorAction SilentlyContinue)) { Start-Preview }

    # ===== K: 拡張になったcb, k(X39〜X41)
    Run-Section "K" {
        Set-Clip -Value "会議の議事録の下書きです.`r`n2行目: 次回は12/20です."
        Start-Sleep -Milliseconds 600
        Set-Clip -Path (Join-Path $sb "chk-memo.txt")
        Start-Sleep -Milliseconds 600
        if (Open-Launcher) { Search-Text "cb " | Out-Null; Save-Shot "K1 cb(ファイルと2行の文)" | Out-Null }
        Close-Launcher
        $np = Start-Mine "notepad.exe"
        if (Open-Launcher) {
            Search-Text "cb 議事録" | Out-Null
            [E2E]::Press($VK.Enter); Start-Sleep -Milliseconds 1500
        }
        $np.Refresh()
        $edit = [ImeKey]::FindWindowEx($np.MainWindowHandle, [IntPtr]::Zero, "Edit", $null)
        $txt = if ($edit -ne [IntPtr]::Zero) { [ImeKey]::TextOf($edit) } else { "" }
        Write-Host "  メモ帳の中身: $($txt.Replace("`r`n", ' / '))"
        Check "K2 cbの行でEnterすると前のアプリ(メモ帳)に貼る(改行も)" ($txt -match "議事録の下書き" -and $txt -match "2行目")
        if (-not $np.HasExited) { $np | Stop-Process -Force }
        $np = Start-Mine "notepad.exe"
        if (Open-Launcher) {
            Search-Text "k " | Out-Null; Start-Sleep -Milliseconds 1500
            Save-Shot "K3a k(空. どれも選ばれていない)" | Out-Null
            $last = Search-Text "k notepad"
            Save-Shot "K3b k notepad" | Out-Null
            [E2E]::Press($VK.Enter)
            Check "K3 メモ帳の行のEnterでメモ帳が終わる" (Wait-Until { $np.HasExited } 5000)
        }
        Close-Launcher
        if (Open-Launcher) {
            $last = Search-Text "k msedge"
            $n = (Get-Log).Length
            [E2E]::Press($VK.Enter); Start-Sleep -Milliseconds 1200
            Save-Shot "K4 数の付いた行で1回Enter(確認)" | Out-Null
            Write-Host ("  " + (((Get-LogSince $n) -split "`n" | Where-Object { $_ -match "kill" }) -join " / "))
            Check "K4 2つ以上のプロセスは1回目で終わらせず確認する" ((Get-LogSince $n) -match "kill ask" -or $last -notmatch "kill \d")
            [E2E]::Press($VK.Esc); Start-Sleep -Milliseconds 400
        }
        Close-Launcher
    }

    # ===== E: 拡張の許可と設定画面のExtensions(X31〜X33)
    Run-Section "E" {
        $gs = @'
// 確認の試しの拡張. Googleの検索候補を出す
const api = "https://suggestqueries.google.com/complete/";
export const meta = {
  api: 1, keyword: "gs", title: "Google候補(試し)", net: [api],
  settings: [{ key: "memo", label: "Test secret", secret: true }],
  examples: [{ input: "hikidashi", detail: true, settings: { memo: "abc" },
    http: [{ url: api + "search", json: ["hikidashi", ["hikidashi launcher", "hikidashi 意味"]] }],
    expect: ["hikidashi launcher", "hikidashi 意味"] }],
};
export function search(query, ctx) {
  if (!query.trim()) return [];
  const r = ctx.http({ url: api + "search?client=firefox&hl=ja&ie=utf-8&oe=utf-8&q=" + encodeURIComponent(query) });
  if (r.status !== 200) throw new Error("Google returned HTTP " + r.status);
  return JSON.parse(r.text)[1].map(s => ({
    title: s, subtitle: "Google候補 · Enterで検索",
    url: "https://www.google.com/search?q=" + encodeURIComponent(s),
  }));
}
export function detail(row, ctx) {
  const memo = ctx.settings.memo || "";
  return "「" + row.title + "」をGoogleで検索します.\n\nTest secret: " + (memo ? "保存済み(" + memo.length + "文字)" : "未設定");
}
'@
        Write-Text (Join-Path $extDir "gsuggest.js") $gs
        if (Open-Launcher) {
            $n = (Get-Log).Length
            Clear-Input; [E2E]::Type("gs "); Start-Sleep -Milliseconds 1500
            Check "E1 許可を聞く" ((Get-LogSince $n) -match "ext: ask allow gsuggest")
            Save-Shot "E1 Allow Google候補(試し)? と箱" | Out-Null
            [E2E]::Press($VK.Enter); Start-Sleep -Milliseconds 800
            Check "E2a 許可した" ((Get-LogSince $n) -match "ext: allowed gsuggest")
            Clear-Input; [E2E]::Type("gs "); Start-Sleep -Milliseconds 300
            Set-ImeOn; Type-Keys "tenki"; Start-Sleep -Milliseconds 500; [E2E]::Press($VK.Space); Start-Sleep -Milliseconds 500; [E2E]::Press($VK.Enter); Set-ImeOff
            Start-Sleep -Milliseconds 2500
            Save-Shot "E2 gs 天気(Googleの候補)" | Out-Null
            Write-Host ("  " + (((Get-LogSince $n) -split "`n" | Where-Object { $_ -match "ext: (http|search)" } | Select-Object -Last 3) -join " / "))
            Check "E2 候補が出る(通信した)" ((Get-LogSince $n) -match "ext: http GET https://suggestqueries")
            # E3: 速く打って途中を消す
            Clear-Input; [E2E]::Type("gs hikidashi launcher"); foreach ($i in 1..4) { [E2E]::Press($VK.Back) }; [E2E]::Type("cher"); Start-Sleep -Milliseconds 2000
            Save-Shot "E3 速く打って打ち直した" | Out-Null
            Clear-Input; [E2E]::Type("gs "); Set-ImeOn; Type-Keys "tenki"; [E2E]::Press($VK.Space); Start-Sleep -Milliseconds 400; [E2E]::Press($VK.Enter); Set-ImeOff
            Start-Sleep -Milliseconds 2000
            [E2E]::Press($VK.Down); Start-Sleep -Milliseconds 2000
            Save-Shot "E4 2行目を選んだ(右の欄)" | Out-Null
        }
        Close-Launcher
        $w = Open-SettingsPage 9
        if ($w) {
            Save-Shot "E5 Extensions" | Out-Null
            $lb = @([E2E]::VisibleChildren($w.Handle) | Where-Object { $_.ClassName -match "ListBox|SysListView32" }) | Where-Object { @([E2E]::ListTexts($_.Handle) | Where-Object { $_ -match "Google" }).Count -gt 0 } | Select-Object -First 1
            if ($lb) {
                $items = @([E2E]::ListTexts($lb.Handle)); $idx = 0; for ($i = 0; $i -lt $items.Count; $i++) { if ($items[$i] -match "Google") { $idx = $i } }
                [E2E]::Focus($lb.Handle) | Out-Null; [E2E]::Press(0x24); for ($i = 0; $i -lt $idx; $i++) { [E2E]::Press($VK.Down) }
                Start-Sleep -Milliseconds 800
                Save-Shot "E5b Google候補(試し)を選んだ" | Out-Null
                $w = Get-Settings
                $test = Find-Child $w '^(Test|試す)$' "Button"
                if ($test) { Click-Child $test; Start-Sleep -Milliseconds 4000; Save-Shot "E6 Testを押した" | Out-Null }
                Check "E6 Testのボタンがある" ([bool]$test)
            } else { Check "E5 拡張の一覧が見つかる" $false }
        }
        Close-Settings
        # E8: オフにすると出ない(設定画面のチェックと同じ設定)
        Add-ConfigText "[extensions]`noff = [`"gsuggest`"]"
        if (Open-Launcher) { $n = (Get-Log).Length; $last = Search-Text "gs tenki"; Save-Shot "E8a オフにした" | Out-Null; Check "E8 オフにすると候補を問い合わせない" (-not ((Get-LogSince $n) -match "ext: http GET https://suggestqueries")) }
        Close-Launcher
        Set-Config ([regex]::Replace([IO.File]::ReadAllText($cfg), '(?ms)^\[extensions\]\s*\r?\noff = \["gsuggest"\]\s*', ''))
        # E9: 壊れた拡張
        Write-Text (Join-Path $extDir "broken.js") "// わざと読めなくした拡張`nexport const meta = { api: 1, keyword: `"brk`", title: `"壊れた拡張(試し)`" };`nexport function search(query) {`n  return [{ title: query ];`n}`n"
        $w = Open-SettingsPage 9
        if ($w) {
            $lb = @([E2E]::VisibleChildren($w.Handle) | Where-Object { $_.ClassName -match "ListBox|SysListView32" }) | Where-Object { @([E2E]::ListTexts($_.Handle) | Where-Object { $_ -match "broken" }).Count -gt 0 } | Select-Object -First 1
            if ($lb) {
                $items = @([E2E]::ListTexts($lb.Handle)); $idx = 0; for ($i = 0; $i -lt $items.Count; $i++) { if ($items[$i] -match "broken") { $idx = $i } }
                [E2E]::Focus($lb.Handle) | Out-Null; [E2E]::Press(0x24); for ($i = 0; $i -lt $idx; $i++) { [E2E]::Press($VK.Down) }
                Start-Sleep -Milliseconds 800
                Save-Shot "E9 壊れた拡張を選んだ" | Out-Null
                $copy = Find-Child (Get-Settings) '^(Copy error|エラーをコピー)$' "Button"
                if ($copy) { Set-Clip -Value "-"; Click-Child $copy; Start-Sleep -Milliseconds 600; $c = Get-Clip; Write-Host "  Copy error: $c"; Check "E9 Copy errorで行と列つきのエラー" ($c -match "broken\.js:\d+:\d+") }
                else { Check "E9 Copy errorのボタンがある" $false }
            } else { Check "E9 壊れた拡張が一覧に出る" $false }
        }
        Close-Settings
        Remove-Item (Join-Path $extDir "broken.js") -Force -ErrorAction SilentlyContinue
    }

    # ===== T: --ext-test(X34)
    Run-Section "T" {
        $gsPath = Join-Path $extDir "gsuggest.js"
        if (Test-Path $gsPath) {
            $o1 = & cmd.exe /c "`"$exePath`" --ext-test `"$gsPath`" 2>&1"
            Write-Host ("  T1: " + ($o1 -join " / ")); Check "T1 --ext-testで例がOK" (($o1 -join "`n") -match "1 examples, 0 failed")
            $o2 = & cmd.exe /c "`"$exePath`" --ext-test `"$gsPath`" 天気 2>&1"
            Write-Host ("  T2: " + ($o2 -join " / ")); Check "T2 入力を足すとその文字で動かす(通信なしなので通信のエラーか0行)" ($o2.Count -gt 0)
            $o3 = & cmd.exe /c "`"$exePath`" --ext-test `"$gsPath`" 天気 --online 2>&1"
            Write-Host ("  T3: " + ($o3 -join " / ")); Check "T3 --onlineで本当に通信して候補が出る" (($o3 -join "`n") -match "天気")
            ($o1 + "----" + $o2 + "----" + $o3) | Set-Content -Encoding UTF8 (Join-Path $Out "ext-test.txt")
            # T4: WSLのターミナルから動かす(確認のページの文と同じ)
            if ($script:HasWsl) {
                $sh = "A=`$(cmd.exe /c 'echo %APPDATA%' 2>/dev/null | tr -d '\r'); U=`$(cmd.exe /c 'echo %USERPROFILE%' 2>/dev/null | tr -d '\r'); `$(wslpath `$U)/hikidashi-v1/bin/Hikidashi.exe --ext-test `$A\\Hikidashi-v1\\extensions\\gsuggest.js; echo exit `$?`n"
                [IO.File]::WriteAllText((Join-Path $sb "t4.sh"), $sh.Replace("`r", ""), $utf8)
                $r = Invoke-Wsl @("-d", $script:WslDistro, "--", "sh", "/mnt/c/Users/$env:USERNAME/sandbox/hikidashi/t4.sh")
                Write-Host ("  T4: " + ($r.Text -replace "`r?`n", " / "))
                $r.Text | Set-Content -Encoding UTF8 (Join-Path $Out "ext-test-wsl.txt")
                Check "T4 WSLから--ext-testが通る" ($r.Text -match "gsuggest\.js: OK" -and $r.Text -match "1 examples, 0 failed" -and $r.Text -match "exit 0")
                Check "T4 日本語が化けない" ($r.Text -notmatch "\uFFFD|縺|繧")
            } else { Write-Host "  T4: WSLのLinuxがないので見ない" }
        } else { Check "T 拡張がある(Eを先に)" $false }
    }

    # ===== F: 一致がないときの行(X26)
    Run-Section "F" {
        if (Open-Launcher) {
            Clear-Input; Set-ImeOn; Type-Keys "asitanokaiginogidai"; [E2E]::Press($VK.Space); Start-Sleep -Milliseconds 500; [E2E]::Press($VK.Enter); Set-ImeOff
            Start-Sleep -Milliseconds 1500
            Save-Shot "F1 一致がない日本語の文" | Out-Null
        }
        Close-Launcher
        $t = [IO.File]::ReadAllText($cfg)
        Add-ConfigText "[[fallback]]`nbuiltin = `"chatgpt`"`n`n[[fallback]]`nbuiltin = `"google`"`n`n[[fallback]]`nname = `"Wikipedia`"`nurl = `"https://ja.wikipedia.org/w/index.php?search={q}`""
        if (Open-Launcher) {
            Clear-Input; Set-ImeOn; Type-Keys "asitanokaiginogidai"; [E2E]::Press($VK.Space); Start-Sleep -Milliseconds 500; [E2E]::Press($VK.Enter); Set-ImeOff
            Start-Sleep -Milliseconds 1500
            [E2E]::Press($VK.Down); [E2E]::Press($VK.Down); Start-Sleep -Milliseconds 500
            Save-Shot "F3a Wikipediaの行を選んだ" | Out-Null
            $n = (Get-Log).Length
            [E2E]::Press($VK.Enter); Start-Sleep -Milliseconds 2500
            Write-Host ("  " + (((Get-LogSince $n) -split "`n" | Where-Object { $_ -match "open|url|wikipedia" } | Select-Object -Last 3) -join " / "))
            Check "F3 Wikipediaで打った日本語のまま開く" ((Get-LogSince $n) -match "wikipedia\.org/w/index\.php\?search=%E")
        }
        Close-Launcher
        Set-Config $t
    }

    # ===== A: 操作とスクリプトの入力(X24, X29)
    Run-Section "A" {
        # A1: ここでWSLを開く(設定の[actions]のbuiltinにwsl_here)
        if ($script:HasWsl) {
            $t = [IO.File]::ReadAllText($cfg)
            if ($t -match '(?m)^\[actions\]') { $t = [regex]::Replace($t, '(?m)^\[actions\][ \t\r]*$', "[actions]`nbuiltin = [`"wsl_here`"]", 1) } else { $t = $t.TrimEnd() + "`n`n[actions]`nbuiltin = [`"wsl_here`"]`n" }
            Set-Config $t
            $beforeWsl = @(Get-CimInstance Win32_Process -Filter "Name='wsl.exe'" | ForEach-Object { $_.ProcessId })
            if (Open-Launcher) {
                Search-Text "chk-folder" | Out-Null
                $n = (Get-Log).Length
                [E2E]::Press($VK.Right)
                $m = Get-MenuAfter $n
                if (Select-MenuItem $m "Open WSL here") {
                    [E2E]::Press($VK.Enter)
                    $new = $null
                    Wait-Until { $script:newWsl = @(Get-CimInstance Win32_Process -Filter "Name='wsl.exe'" | Where-Object { $beforeWsl -notcontains $_.ProcessId }); $script:newWsl.Count -gt 0 } 8000 | Out-Null
                    Start-Sleep -Seconds 2
                    Save-Screen "A1 ここでWSLを開いた(画面全体)" | Out-Null
                    $cl = ($script:newWsl | ForEach-Object { $_.CommandLine }) -join " | "
                    Write-Host "  A1: $cl"
                    Check "A1 WSLがそのフォルダーで開く" ($cl -match "--cd" -and $cl -match "chk-folder")
                    foreach ($w in $script:newWsl) { Stop-Process -Id $w.ProcessId -Force -ErrorAction SilentlyContinue }
                } else { Check "A1 →のメニューにOpen WSL hereがある" $false }
            }
            Close-Launcher
        } else { Write-Host "  A1: WSLのLinuxがないので見ない" }
        Write-Text (Join-Path $scriptDir "check39-count.ps1") "# @hikidashi.title Check39 count`n# @hikidashi.for folder`n# @hikidashi.wait none`n# @hikidashi.argument メモ`nparam([string]`$Path, [string]`$Memo)`nStart-Sleep -Seconds 5`n`$n = @(Get-ChildItem -LiteralPath `$Path -File).Count`n`"`$Memo - `$n files`"`n" $utf8Bom
        Write-Text (Join-Path $scriptDir "check39.ps1") "# @hikidashi.title Check39 inputs`n# @hikidashi.keyword chk39`n# @hikidashi.argument folder`n# @hikidashi.argument 種類 choices=議事録,見積書,報告書`n# @hikidashi.argument メモ?`nparam([string]`$Folder, [string]`$Kind, [string]`$Memo)`n`"`$Kind / `$Memo / `$Folder`" | Set-Content -Encoding UTF8 `"$sb\chk39-out.txt`"`n`"`$Kind / `$Memo / `$Folder`"`n" $utf8Bom
        Start-Sleep -Milliseconds 1500
        if (Open-Launcher) {
            Search-Text "chk-folder" | Out-Null
            $n = (Get-Log).Length
            [E2E]::Press($VK.Right)
            $m = Get-MenuAfter $n
            if (Select-MenuItem $m "Check39 count") {
                [E2E]::Press($VK.Enter); Start-Sleep -Milliseconds 1000
                Save-Shot "A2a 初めての確認の行" | Out-Null
                [E2E]::Press($VK.Enter); Start-Sleep -Milliseconds 1000
                Set-ImeOn; Type-Keys "tesuto"; Start-Sleep -Milliseconds 600
                Save-Shot "A2b メモの欄で変換中" | Out-Null
                [E2E]::Press($VK.Enter); Set-ImeOff; Start-Sleep -Milliseconds 300
                $n2 = (Get-Log).Length
                [E2E]::Press($VK.Enter); Start-Sleep -Milliseconds 400
                Save-Shot "A2c Started の帯" | Out-Null
                Check "A2 待たない操作が終わって通知する" (Wait-Until { (Get-LogSince $n2) -match "(?i)finished|notify|exit 0" } 15000)
                Start-Sleep -Milliseconds 800
                Save-Corner "A2d 終わりの通知" | Out-Null
            } else { Check "A2 →のメニューにCheck39 countがある" $false }
        }
        Close-Launcher
        Remove-Item (Join-Path $sb "chk39-out.txt") -Force -ErrorAction SilentlyContinue
        if (Open-Launcher) {
            Clear-Input; [E2E]::Type("chk39 chk-fo"); Start-Sleep -Milliseconds 1500
            Save-Shot "A3 chk39 の後にフォルダーの名前" | Out-Null
            [E2E]::Press($VK.Space); Start-Sleep -Milliseconds 300
            Set-ImeOn; Type-Keys "gizi"; Start-Sleep -Milliseconds 600
            Save-Shot "A4a 種類の欄で変換中" | Out-Null
            [E2E]::Press($VK.Space); Start-Sleep -Milliseconds 400; [E2E]::Press($VK.Enter); Set-ImeOff; Start-Sleep -Milliseconds 400
            Save-Shot "A4b 議事と確定したあと" | Out-Null
            [E2E]::Press($VK.Tab); Start-Sleep -Milliseconds 400
            Save-Shot "A4c Tabで続きを入れた" | Out-Null
            [E2E]::Press($VK.Space); Start-Sleep -Milliseconds 300
            Set-ImeOn; Type-Keys "mijikaibun"; [E2E]::Press($VK.Space); Start-Sleep -Milliseconds 400; [E2E]::Press($VK.Enter); Set-ImeOff
            [E2E]::Press($VK.Enter); Start-Sleep -Milliseconds 1000
            Save-Shot "A5a 初めての確認の行" | Out-Null
            [E2E]::Press($VK.Enter); Start-Sleep -Milliseconds 3000
            Save-Shot "A5b 出力" | Out-Null
            $o = if (Test-Path (Join-Path $sb "chk39-out.txt")) { [IO.File]::ReadAllText((Join-Path $sb "chk39-out.txt")) } else { "" }
            Write-Host "  chk39: $o"
            Check "A5 種類, メモ, フォルダーが渡る" ($o -match "議事録" -and $o -match "chk-folder")
        }
        Close-Launcher
    }

    # ===== D: 辞書モード(X28)
    Run-Section "D" {
        $rows = "よみ,表記,説明`r`nLNA,低雑音増幅器,Low Noise Amplifier. 受信の最初の増幅器`r`nていれい,定例会議,毎週の部内の会議`r`n"
        New-Item -ItemType Directory -Force -Path $dictDir | Out-Null
        [IO.File]::WriteAllText((Join-Path $dictDir "check39.csv"), $rows, [Text.Encoding]::GetEncoding(932))
        if (Open-Launcher) { Search-Text "dic " | Out-Null; Save-Shot "D2 dic(Shift_JISのCSV)" | Out-Null }
        Close-Launcher
        [IO.File]::WriteAllText((Join-Path $dictDir "check39.csv"), $rows, $utf8Bom)
        if (Open-Launcher) { Search-Text "dic " | Out-Null; Save-Shot "D3 dic(UTF-8のCSV)" | Out-Null }
        Close-Launcher
        if (Open-Launcher) {
            Search-Text "dic lna" | Out-Null
            $n = (Get-Log).Length
            [E2E]::Press($VK.Enter)
            $m = Get-MenuAfter $n
            Save-Shot "D4 Look up の一覧" | Out-Null
            Check "D4 調べる先とコピーが並ぶ" ($m -match "Ask ChatGPT" -and $m -match "Search Google" -and $m -match "Copy word")
            [E2E]::Press($VK.Esc)
        }
        Close-Launcher
        # D1, D3: Excelで保存したCSV(「CSV (コンマ区切り)」= 6, 「CSV UTF-8 (コンマ区切り)」= 62)
        if ($script:HasExcel) {
            $xrows = @(@("よみ", "表記", "説明"), @("LNA", "低雑音増幅器", "Low Noise Amplifier. 受信の最初の増幅器"), @("ていれい", "定例会議", "毎週の部内の会議"))
            foreach ($f in @(@(6, "D1 ExcelのCSV(コンマ区切り)"), @(62, "D3 ExcelのCSV UTF-8"))) {
                $tmp = Join-Path $sb "chk-excel.csv"
                try { Save-WithExcel $tmp $f[0] $xrows } catch { Write-Host "  Excel: $_" }
                if (Test-Path $tmp) {
                    $bytes = [IO.File]::ReadAllBytes($tmp)
                    Write-Host ("  " + $f[1] + ": " + $bytes.Length + " bytes, head " + (($bytes[0..5] | ForEach-Object { $_.ToString("X2") }) -join " "))
                    Copy-Item $tmp (Join-Path $dictDir "check39.csv") -Force
                    Start-Sleep -Milliseconds 1500
                    $n = (Get-Log).Length
                    $top = ""
                    if (Open-Launcher) { Search-Text "dic " | Out-Null; $top = Search-Text "dic lna"; Save-Shot $f[1] | Out-Null }
                    Close-Launcher
                    $l = Get-LogSince $n
                    Write-Host ("  " + ((($l -split "`n") | Where-Object { $_ -match "dict|check39" } | Select-Object -Last 4) -join " / "))
                    Check ($f[1] + " 読めた(1行目が低雑音増幅器. エラーなし)") ("$top" -match 'top "低雑音増幅器"' -and $l -notmatch "(?i)dict.*(error|failed)")
                } else { Check ($f[1] + " Excelで保存できた") $false }
            }
        } else { Write-Host "  D1, D3: ExcelがCOMで動かないので見ない" }
    }

    # ===== L: エイリアスの種類のタブとグループ(X55)
    Run-Section "L" {
        $t = [IO.File]::ReadAllText($cfg)
        Add-ConfigText "[[command]]`nname = `"chk51`"`nfolder = '$sb\chk-folder'`ngroup = `"案件`""
        $w = Open-SettingsPage 8
        if ($w) {
            Save-Shot "L1a Aliases(All)" | Out-Null
            foreach ($tab in "Apps|アプリ", "Web pages|Webページ", "Commands|コマンド", "Files|ファイル", "Folders|フォルダー") {
                $b = Find-Child (Get-Settings) ("^(" + $tab + ")( \d+)?$")
                if ($b) { Click-Child $b; Start-Sleep -Milliseconds 700; Save-Shot "L1 タブ $tab" | Out-Null } else { Write-Host "  タブ $tab が見つからない" }
            }
            $g = Find-Child (Get-Settings) '^案件 \d+$'
            Check "L2 Foldersのタブに案件のボタン" ([bool]$g)
            if ($g) { Click-Child $g; Start-Sleep -Milliseconds 700; Save-Shot "L3 案件のボタンを押した" | Out-Null }
        }
        Close-Settings
        Set-Config $t
    }

    # ===== S: 設定の書き出しと読み込み(X55)
    Run-Section "S" {
        $zip = Join-Path $sb "chk-export.zip"
        Remove-Item $zip -Force -ErrorAction SilentlyContinue
        $w = Open-Settings
        $b = Find-Child $w '^(Export|書き出す)'
        if ($b) {
            Click-Child $b; Start-Sleep -Milliseconds 1200
            Save-Shot "S1 Export settings の確かめ" | Out-Null
            $dlg = Get-AppWindows | Where-Object { $_.Title -match "Export settings|書き出す" -or $_.ClassName -eq "#32770" } | Select-Object -First 1
            $ok = if ($dlg) { Find-Child $dlg '^(Export|書き出す)' "Button" } else { $null }
            if ($ok) {
                Click-Child $ok; Start-Sleep -Milliseconds 1500
                Save-Shot "S2a 保存の画面" | Out-Null
                Set-Clip -Value $zip
                [E2E]::Press($VK.A, $VK.Ctrl); [E2E]::Press($VK.V, $VK.Ctrl); Start-Sleep -Milliseconds 300; [E2E]::Press($VK.Enter)
                Check "S2 zipができる" (Wait-Until { Test-Path $zip } 6000)
            } else { Check "S1 確かめの画面のExport…がある" $false }
        } else { Check "S1 Export…のボタンがある" $false; Write-Host ("  子: " + ((@([E2E]::VisibleChildren($w.Handle)) | ForEach-Object { $_.ClassName + ':' + $_.Title }) -join ' / ')) }
        Close-Settings
        if (Test-Path $zip) {
            Add-Type -AssemblyName System.IO.Compression.FileSystem
            $z = [IO.Compression.ZipFile]::OpenRead($zip)
            try {
                $names = @($z.Entries | ForEach-Object { $_.FullName }); Write-Host ("  zip: " + ($names -join ", "))
                $e = $z.Entries | Where-Object { $_.FullName -eq "config.toml" } | Select-Object -First 1
                $sr = New-Object IO.StreamReader($e.Open()); $c = $sr.ReadToEnd(); $sr.Close()
                Check "S3 ユーザーフォルダーのパスは%USERPROFILE%に" (-not ($c -match [regex]::Escape($env:USERPROFILE)))
                Check "S3 秘密は入らない" (-not ($names -contains "secrets.dat"))
            } finally { $z.Dispose() }
            $w = Open-Settings
            $b = Find-Child $w '^(Import|読み込む)'
            if ($b) {
                Click-Child $b; Start-Sleep -Milliseconds 1500
                Set-Clip -Value $zip
                [E2E]::Press($VK.A, $VK.Ctrl); [E2E]::Press($VK.V, $VK.Ctrl); Start-Sleep -Milliseconds 300; [E2E]::Press($VK.Enter); Start-Sleep -Milliseconds 1500
                Save-Shot "S4a 読み込みの確かめ" | Out-Null
                $dlg = Get-AppWindows | Where-Object { $_.ClassName -eq "#32770" -or $_.Title -match "Import|読み込む" } | Select-Object -First 1
                $rep = if ($dlg) { Find-Child $dlg '^(Replace|置き換える)' "Button" } else { $null }
                if ($rep) { Click-Child $rep; Start-Sleep -Milliseconds 2500; Save-Shot "S4b 読み込んだあと" | Out-Null }
                Check "S4 読み込む前の控え(backup-)ができる" (@(Get-ChildItem $cfgDir -Directory -Filter "backup-*" -ErrorAction SilentlyContinue).Count -gt 0)
            } else { Check "S4 Import…のボタンがある" $false }
            Close-Settings
        }
    }

    # ===== W: ワークスペース(X56)
    Run-Section "W" {
        $before = @(Get-TopWindows | ForEach-Object { $_.Win.Handle })
        $np = Start-Mine "notepad.exe" @("`"$sb\chk-memo.txt`"")
        Start-Process explorer.exe "`"$sb\chk-folder`""; Start-Sleep -Seconds 2
        $chrome = "C:\Program Files\Google\Chrome\Application\chrome.exe"
        if (Test-Path $chrome) { Start-Process $chrome "--new-window https://example.com/"; Start-Sleep -Seconds 4 }
        $np2 = Start-Mine "notepad.exe" @("`"$sb\chk-page.html`"")
        # W1: Excelのブックも置く(ExcelがCOMで動くときだけ. ブックは作業用のフォルダーに作る)
        if ($script:HasExcel) {
            $book = Join-Path $sb "chk-book.xlsx"
            if (-not (Test-Path $book)) { try { Save-WithExcel $book 51 @(,@("hikidashi own-check")) } catch { Write-Host "  Excel: $_" } }
            if (Test-Path $book) { Start-Process $book; Wait-Until { Get-TopWindows | Where-Object { $_.Name -eq "EXCEL" -and $_.Win.Title -match "chk-book" } } 30000 | Out-Null; Start-Sleep -Seconds 2 }
        }
        $mine = @(Get-TopWindows | Where-Object { $before -notcontains $_.Win.Handle -and $_.Name -match "^(notepad|explorer|chrome|EXCEL)$" })
        Write-Host ("  開いたウィンドウ: " + (($mine | ForEach-Object { "$($_.Name): $($_.Win.Title)" }) -join " / "))
        if (Open-Launcher) {
            Search-Text "ws 確認朝" | Out-Null
            Save-Shot "W1 ws 確認朝(保存する行)" | Out-Null
            $n = (Get-Log).Length
            [E2E]::Press($VK.Enter); Start-Sleep -Milliseconds 1500
            Save-Shot "W2a 保存した" | Out-Null
            Search-Text "ws " | Out-Null
            Save-Shot "W2b ws の一覧" | Out-Null
        }
        Close-Launcher
        $wsFile = Join-Path $extDir "data\workspace.json"
        Check "W2 workspace.jsonに保存" ((Test-Path $wsFile) -and ([IO.File]::ReadAllText($wsFile) -match "確認朝"))
        foreach ($x in $mine) { Close-Window $x.Win }
        Start-Sleep -Seconds 2
        $before2 = @(Get-TopWindows | ForEach-Object { $_.Win.Handle })
        if (Open-Launcher) {
            Search-Text "ws 確認朝" | Out-Null
            [E2E]::Press($VK.Down); Start-Sleep -Milliseconds 200
            $n = (Get-Log).Length
            [E2E]::Press($VK.Enter)
            Check "W3 再現が終わる" (Wait-Until { (Get-LogSince $n) -match "(?i)restored|arrange" } 30000)
            Start-Sleep -Seconds 3
            Save-Screen "W3 再現したあと(画面全体)" | Out-Null
            Write-Host ("  " + (((Get-LogSince $n) -split "`n" | Where-Object { $_ -match "windows:|arrange|Restored" } | Select-Object -Last 8) -join " / "))
            Check "W5 既定と違うアプリ(メモ帳)でhtmlを開き直す" ((Get-LogSince $n) -match 'with the saved app')
        }
        Close-Launcher
        $again = @(Get-TopWindows | Where-Object { $before2 -notcontains $_.Win.Handle -and $_.Name -match "^(notepad|explorer|chrome|EXCEL)$" })
        Write-Host ("  再現したウィンドウ: " + (($again | ForEach-Object { "$($_.Name): $($_.Win.Title)" }) -join " / "))
        if ($script:HasExcel) { Check "W3 Excelのブックも開き直す" ([bool]($again | Where-Object { $_.Name -eq "EXCEL" -and $_.Win.Title -match "chk-book" })) }
        foreach ($x in $again) { Close-Window $x.Win }
        Start-Sleep -Seconds 1
    }

    # ===== VW: 検索の行をクリックして開く(VW2. K119でクリックが窓を動かすだけになることがあった)
    Run-Section "VW" {
        $g = [System.Drawing.Graphics]::FromHwnd([IntPtr]::Zero); $scale = $g.DpiX / 96; $g.Dispose()
        $ok = 0
        foreach ($i in 1..3) {
            if (Open-Launcher) {
                Search-Text "chk-memo" | Out-Null
                $w = Get-Launcher; $n = (Get-Log).Length
                [E2E]::Click($w.X + [int](300 * $scale), $w.Y + [int](92 * $scale), $false)
                $opened = Wait-Until { (Get-TopWindows | Where-Object { $_.Name -eq "notepad" -and $_.Win.Title -match "chk-memo" }) } 6000
                $l = Get-LogSince $n
                Write-Host ("  $i 回目: " + ((($l -split "`n") | Where-Object { $_ -match "open|click|move" } | Select-Object -Last 3) -join " / "))
                $w2 = Get-Launcher
                if ($w2 -and ([Math]::Abs($w2.X - $w.X) -gt 3 -or [Math]::Abs($w2.Y - $w.Y) -gt 3)) { Write-Host "  窓が動いた: ($($w.X),$($w.Y)) -> ($($w2.X),$($w2.Y))" }
                if ($opened) { $ok++ } else { Save-Shot "VW2 $i 回目で開かなかった" | Out-Null }
                Start-Sleep -Milliseconds 500
                Get-TopWindows | Where-Object { $_.Name -eq "notepad" -and $_.Win.Title -match "chk-memo" } | ForEach-Object { Close-Window $_.Win }
                Start-Sleep -Milliseconds 800
            }
            Close-Launcher
        }
        Check "VW2 行のクリックで3回とも開く" ($ok -eq 3)
    }

    # ===== X: 2つ目の窓を開けないアプリを覚えて, 次は待たずに動かす(X64). Tailscaleの窓で見る
    Run-Section "X" {
        $ts = Get-Process tailscale-ipn -ErrorAction SilentlyContinue | ForEach-Object { [E2E]::Windows($_.Id) } | Where-Object { $_.Width -gt 300 } | Select-Object -First 1
        if (-not $ts) { Check "X Tailscaleの窓が出ている" $false; return }
        $orig = [E2E]::Rect($ts.Handle)
        "Tailscaleの窓: " + ($orig -join ",")
        Remove-Item (Join-Path $cfgDir "single-window-apps.txt") -Force -ErrorAction SilentlyContinue
        $np = Start-Mine "notepad.exe"
        $mineNp = @($np.Id)
        try {
            if (Open-Launcher) { Search-Text "ws 確認X" | Out-Null; [E2E]::Press($VK.Enter); Start-Sleep -Milliseconds 1500 }
            Close-Launcher
            # 再現で開き直すのをメモ帳とTailscaleだけにする(ほかの窓は使っている人のもの)
            $wsFile = Join-Path $extDir "data\workspace.json"
            $ws = [IO.File]::ReadAllText($wsFile) | ConvertFrom-Json
            $e = @($ws.workspaces) | Where-Object { $_.name -eq "確認X" } | Select-Object -First 1
            $e.windows = @(@($e.windows) | Where-Object { "$($_.exe)" -match '(notepad|tailscale-ipn)\.exe$' })
            Write-Text $wsFile ($ws | ConvertTo-Json -Depth 10)
            Write-Host ("  保存した窓: " + ((@($e.windows) | ForEach-Object { "$($_.app) $($_.x),$($_.y) $($_.w)x$($_.h)" }) -join " / "))
            Check "X 保存した窓にTailscaleとメモ帳がある" (@($e.windows).Count -eq 2)
            foreach ($round in 1, 2) {
                [E2E]::Move($ts.Handle, $orig[0] + 160, $orig[1] + 90, $orig[2], $orig[3]) | Out-Null
                Start-Sleep -Milliseconds 500
                $beforeNp = @(Get-Process notepad -ErrorAction SilentlyContinue | ForEach-Object { $_.Id })
                $n = (Get-Log).Length
                $sw = [Diagnostics.Stopwatch]::StartNew()
                if (Open-Launcher) { Search-Text "ws 確認X" | Out-Null; [E2E]::Press($VK.Down); Start-Sleep -Milliseconds 200; [E2E]::Press($VK.Enter) }
                $done = Wait-Until { (Get-LogSince $n) -match 'windows: arrange done' } 60000
                $ms = $sw.ElapsedMilliseconds
                $l = Get-LogSince $n
                Write-Host ("  $round 回目 ($ms ms): " + ((($l -split "`n") | Where-Object { $_ -match "windows: " } | ForEach-Object { $_.Trim() }) -join " / "))
                $r = [E2E]::Rect($ts.Handle)
                Check "X$round Tailscaleが保存した位置に戻る" ($done -and [Math]::Abs($r[0] - $orig[0]) -le 8 -and [Math]::Abs($r[1] - $orig[1]) -le 8)
                if ($round -eq 1) { Check "X1 2つ目を開けないアプリとして覚える" ($l -match 'tailscale-ipn\.exe" opened no second window') }
                if ($round -eq 2) { Check "X2 2回目は待たずに動かす(5秒以内)" ($done -and $ms -lt 5000 -and $l -match 'placed "tailscale-ipn\.exe" moved') }
                $mineNp += @(Get-Process notepad -ErrorAction SilentlyContinue | Where-Object { $beforeNp -notcontains $_.Id } | ForEach-Object { $_.Id })
                Close-Launcher
                Save-Screen "X$round 再現したあと" | Out-Null
            }
        } finally {
            [E2E]::Move($ts.Handle, $orig[0], $orig[1], $orig[2], $orig[3]) | Out-Null
            foreach ($id in $mineNp) { Stop-Process -Id $id -Force -ErrorAction SilentlyContinue }
        }
    }

    # ===== G: ChatGPT(VC1〜VC6, VC9, T5, T7, T8). 専用のブラウザーにログインしてあること
    Run-Section "G" {
        $gptEnd = "chatgpt: (put the question only|sent by|could not send|copied and opened)"
        # 専用のブラウザー(専用のプロフィール)の窓. 題は会話の名前になるので, 題では探さない
        function Get-GptWins { @(Get-CimInstance Win32_Process -Filter "Name='msedge.exe' OR Name='chrome.exe'" | Where-Object { $_.CommandLine -match [regex]::Escape("\Hikidashi\ChatGPT\") -and $_.CommandLine -notmatch '--type=' } | ForEach-Object { [E2E]::Windows([int]$_.ProcessId) } | Where-Object { $_.Width -gt 300 -and $_.Title }) }
        function Close-GptWins { foreach ($w in Get-GptWins) { Close-Window $w }; Wait-Until { (Get-GptWins).Count -eq 0 } 8000 | Out-Null; Start-Sleep -Milliseconds 1500 }
        function Show-Gpt([string]$l) { Write-Host ("  " + ((($l -split "`n") | Where-Object { $_ -match "chatgpt:" } | ForEach-Object { $_.Trim() }) -join " / ")) }
        # ChatGPTのウィンドウの範囲だけを撮る(最大化していれば画面全体)
        function Shot-Gpt([string]$Name) {
            $w = Get-GptWins | Select-Object -Last 1
            if (-not $w) { Save-Screen $Name | Out-Null; return }
            $r = [E2E]::Rect($w.Handle); $v = [E2E]::VirtualScreen()
            $x1 = [Math]::Max($v[0], $r[0]); $y1 = [Math]::Max($v[1], $r[1]); $x2 = [Math]::Min($v[0] + $v[2], $r[0] + $r[2]); $y2 = [Math]::Min($v[1] + $v[3], $r[1] + $r[3])
            $script:E2EShotNo++
            $path = Join-Path $Out ("{0:D2}_{1}.png" -f $script:E2EShotNo, ($Name -replace '[\\/:*?"<>|\s]', '_'))
            $bmp = New-Object System.Drawing.Bitmap ([int]($x2 - $x1)), ([int]($y2 - $y1))
            try { $g = [System.Drawing.Graphics]::FromImage($bmp); try { $g.CopyFromScreen([int]$x1, [int]$y1, 0, 0, $bmp.Size) } finally { $g.Dispose() }; $bmp.Save($path, [System.Drawing.Imaging.ImageFormat]::Png) } finally { $bmp.Dispose() }
        }
        function Ask([string]$Text) {
            if (-not (Open-Launcher)) { return "" }
            Clear-Input; [E2E]::Type($Text); Start-Sleep -Milliseconds 1200
            $n = (Get-Log).Length; $sw = [Diagnostics.Stopwatch]::StartNew()
            [E2E]::Press($VK.Enter)
            Wait-Until { (Get-LogSince $n) -match $gptEnd } 60000 | Out-Null
            $l = Get-LogSince $n; Show-Gpt $l; Write-Host "  送るまで $($sw.ElapsedMilliseconds) ms"
            return $l
        }
        Close-GptWins
        # 前の回や調べで残った専用のブラウザーがあると, 起動し直しても窓口が開かない. 先に終わらせる
        Get-CimInstance Win32_Process -Filter "Name='msedge.exe' OR Name='chrome.exe'" | Where-Object { $_.CommandLine -match [regex]::Escape("\Hikidashi\ChatGPT\") } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
        Start-Sleep -Seconds 2
        # VC1, VC2: 一致がない文でEnterし, すぐメモ帳に打ち続ける
        $np = Start-Mine "notepad.exe"
        if (Open-Launcher) {
            Clear-Input; [E2E]::Type("Hikidashiの確かめです. 返事はOKだけでよい"); Start-Sleep -Milliseconds 1200
            Save-Shot "VC1a 一致がない文" | Out-Null
            $n = (Get-Log).Length; $sw = [Diagnostics.Stopwatch]::StartNew()
            [E2E]::Press($VK.Enter); Start-Sleep -Milliseconds 300
            $np.Refresh(); [E2E]::Focus($np.MainWindowHandle) | Out-Null; Start-Sleep -Milliseconds 300
            foreach ($i in 1..12) { [E2E]::Type("abcde"); Start-Sleep -Milliseconds 250 }
            Wait-Until { (Get-LogSince $n) -match $gptEnd } 60000 | Out-Null
            $l = Get-LogSince $n; Show-Gpt $l; Write-Host "  送るまで $($sw.ElapsedMilliseconds) ms"
            Check "VC1 ChatGPTに送る" ($l -match "chatgpt: sent by")
            $np.Refresh(); $edit = [ImeKey]::FindWindowEx($np.MainWindowHandle, [IntPtr]::Zero, "Edit", $null)
            $txt = if ($edit -ne [IntPtr]::Zero) { [ImeKey]::TextOf($edit) } else { "" }
            Check "VC2 待つ間に打った字はメモ帳に全部入る(60字)" ($txt.Length -eq 60)
            Check "VC2 ChatGPTのウィンドウは前に出ない" (@(Get-GptWins | Where-Object { $_.Foreground }).Count -eq 0)
            Start-Sleep -Seconds 6; Shot-Gpt "VC2 ChatGPTの答え"
        }
        if ($np -and -not $np.HasExited) { $np | Stop-Process -Force }
        # VC3: 書く窓で2行
        if (Open-Launcher) {
            Clear-Input; [E2E]::Type("c "); Start-Sleep -Milliseconds 800
            [E2E]::Type("1行目: Hikidashiの確かめです."); [E2E]::Press($VK.Enter, $VK.Shift); [E2E]::Type("2行目: 返事はOKだけでよい")
            Start-Sleep -Milliseconds 600; Save-Shot "VC3a 書く窓で2行" | Out-Null
            $n = (Get-Log).Length; [E2E]::Press($VK.Enter)
            Wait-Until { (Get-LogSince $n) -match $gptEnd } 60000 | Out-Null
            $l = Get-LogSince $n; Show-Gpt $l
            Check "VC3 2行の文を送る" ($l -match "chatgpt: sent by")
            Check "VC4 開いたままの次の質問は新しいウィンドウ" ($l -match "opened a new window in the ChatGPT browser")
            Start-Sleep -Seconds 6; Shot-Gpt "VC3 2行の答え"
        }
        # VC4: もう1つ
        $l = Ask "OKだけ返して"
        Check "VC4 3つ目も新しいウィンドウで送る" ($l -match "opened a new window" -and $l -match "sent by")
        Start-Sleep -Seconds 5; Shot-Gpt "VC4 3つ目の答え"
        # VC9: 送ったあと, 読み込み直しと新しいウィンドウで入力欄に前の文が残らない
        $w = Get-GptWins | Select-Object -Last 1
        if ($w) {
            [E2E]::Focus($w.Handle) | Out-Null; Start-Sleep -Milliseconds 400
            [E2E]::Press(0x74); Start-Sleep -Seconds 5  # F5
            Shot-Gpt "VC9b 読み込み直した(入力欄が空)"
            [E2E]::Press($VK.N, $VK.Ctrl); Start-Sleep -Seconds 2
            [E2E]::Type("chatgpt.com"); [E2E]::Press($VK.Enter); Start-Sleep -Seconds 6
            Save-Screen "VC9c 新しいウィンドウでChatGPT(入力欄が空)" | Out-Null
        }
        # VC6: 全部閉じてから聞く(起動から送るまでの時間)
        Close-GptWins
        Start-Sleep -Seconds 2
        $l = Ask "OKだけ返して(閉じたあと)"
        Check "VC6 閉じたあとも送る(ログインし直さない)" ($l -match "sent by")
        Start-Sleep -Seconds 5; Shot-Gpt "VC6 答え"
        # VC5: ChatGPTのウィンドウを開いたまま, ブックマークを開く. ブックマークはふだんのブラウザーに出て, ChatGPTのウィンドウは変わらない
        $bm = $null
        foreach ($bf in @("$env:LOCALAPPDATA\Microsoft\Edge\User Data\Default\Bookmarks", "$env:LOCALAPPDATA\Google\Chrome\User Data\Default\Bookmarks")) {
            if (-not $bm -and (Test-Path $bf)) {
                $j = [IO.File]::ReadAllText($bf, [Text.Encoding]::UTF8) | ConvertFrom-Json
                function Find-Bm($node) { if ($node.type -eq "url" -and $node.name -match '^[A-Za-z][A-Za-z0-9 ]{3,}' -and $node.url -match '^https://') { return $node }; foreach ($c in @($node.children)) { if ($c) { $r = Find-Bm $c; if ($r) { return $r } } }; return $null }
                foreach ($root in @($j.roots.bookmark_bar, $j.roots.other)) { if (-not $bm) { $bm = Find-Bm $root } }
            }
        }
        $gw = @(Get-GptWins)
        if ($bm -and $gw.Count) {
            $gTitles = ($gw | ForEach-Object { $_.Title }) -join " | "
            $word = ($bm.name -split ' ')[0]
            Write-Host "  VC5 ブックマーク: $($bm.name) $($bm.url) / ChatGPTの窓: $gTitles"
            if (Open-Launcher) {
                Search-Text $word | Out-Null
                Save-Shot "VC5a ブックマークを探した" | Out-Null
                $n = (Get-Log).Length; [E2E]::Press($VK.Enter); Start-Sleep -Seconds 6
                Write-Host ("  " + ((((Get-LogSince $n) -split "`n") | Where-Object { $_ -match "open" } | Select-Object -Last 3) -join " / "))
            }
            Close-Launcher
            Save-Screen "VC5b ブックマークを開いたあと(画面全体)" | Out-Null
            $gTitles2 = (@(Get-GptWins) | ForEach-Object { $_.Title }) -join " | "
            Write-Host "  VC5 ChatGPTの窓(あと): $gTitles2"
            Check "VC5 ChatGPTのウィンドウの題が変わらない(ブックマークのページにならない)" ($gTitles2 -eq $gTitles)
        } else { Write-Host "  VC5: ブックマークかChatGPTのウィンドウがないので見ない" }
        # T5: 設定画面の拡張の区分のAIで作る
        $w = Open-SettingsPage 9
        $b = if ($w) { Find-Child $w '^(Create with AI…|AIで作る…)$' } else { $null }
        if ($b) {
            Click-Child $b; Start-Sleep -Milliseconds 1200
            [E2E]::Type("Wikipedia"); Start-Sleep -Milliseconds 300
            # 日本語入力で打つ(変換の途中と確定のあとを撮る)
            Set-ImeOn; Type-Keys "nokijinodaiwosagasu"; [E2E]::Press($VK.Space); Start-Sleep -Milliseconds 700
            Save-Shot "T5a 日本語入力の変換中" | Out-Null
            [E2E]::Press($VK.Enter); Start-Sleep -Milliseconds 400; Set-ImeOff
            Save-Shot "T5b AIで作るの窓(確定のあと)" | Out-Null
            $dlg = Get-AppWindows | Where-Object { $_.Title -match "Create an extension|AI" -and $_.Width -lt 900 } | Select-Object -First 1
            $ask = if ($dlg) { Find-Child $dlg '^(Ask ChatGPT|ChatGPTに聞く)$' } else { Find-Child (Get-Settings) '^(Ask ChatGPT|ChatGPTに聞く)$' }
            if ($ask) {
                $n = (Get-Log).Length; Click-Child $ask
                Wait-Until { (Get-LogSince $n) -match $gptEnd } 60000 | Out-Null
                $l = Get-LogSince $n; Show-Gpt $l
                Check "T5 頼む文をChatGPTに送る" ($l -match "sent by")
                Start-Sleep -Seconds 45; Shot-Gpt "T5 ChatGPTの答え(拡張)"
            } else { Check "T5 ChatGPTに聞くのボタンがある" $false }
        } else { Check "T5 AIで作るのボタンがある" $false }
        Close-Settings
        Close-Launcher
        Close-GptWins
    }

    # ===== GT: AIで操作を作る流れ(T7, T8. Gのあとに)
    Run-Section "GT" {
        $gptEnd = "chatgpt: (put the question only|sent by|could not send|copied and opened)"
        # 専用のブラウザー(専用のプロフィール)の窓. 題は会話の名前になるので, 題では探さない
        function Get-GptWins { @(Get-CimInstance Win32_Process -Filter "Name='msedge.exe' OR Name='chrome.exe'" | Where-Object { $_.CommandLine -match [regex]::Escape("\Hikidashi\ChatGPT\") -and $_.CommandLine -notmatch '--type=' } | ForEach-Object { [E2E]::Windows([int]$_.ProcessId) } | Where-Object { $_.Width -gt 300 -and $_.Title }) }
        function Close-GptWins { foreach ($w in Get-GptWins) { Close-Window $w }; Wait-Until { (Get-GptWins).Count -eq 0 } 8000 | Out-Null; Start-Sleep -Milliseconds 1500 }
        function Show-Gpt([string]$l) { Write-Host ("  " + ((($l -split "`n") | Where-Object { $_ -match "chatgpt:" } | ForEach-Object { $_.Trim() }) -join " / ")) }
        # ChatGPTのウィンドウの範囲だけを撮る(最大化していれば画面全体)
        function Shot-Gpt([string]$Name) {
            $w = Get-GptWins | Select-Object -Last 1
            if (-not $w) { Save-Screen $Name | Out-Null; return }
            $r = [E2E]::Rect($w.Handle); $v = [E2E]::VirtualScreen()
            $x1 = [Math]::Max($v[0], $r[0]); $y1 = [Math]::Max($v[1], $r[1]); $x2 = [Math]::Min($v[0] + $v[2], $r[0] + $r[2]); $y2 = [Math]::Min($v[1] + $v[3], $r[1] + $r[3])
            $script:E2EShotNo++
            $path = Join-Path $Out ("{0:D2}_{1}.png" -f $script:E2EShotNo, ($Name -replace '[\\/:*?"<>|\s]', '_'))
            $bmp = New-Object System.Drawing.Bitmap ([int]($x2 - $x1)), ([int]($y2 - $y1))
            try { $g = [System.Drawing.Graphics]::FromImage($bmp); try { $g.CopyFromScreen([int]$x1, [int]$y1, 0, 0, $bmp.Size) } finally { $g.Dispose() }; $bmp.Save($path, [System.Drawing.Imaging.ImageFormat]::Png) } finally { $bmp.Dispose() }
        }
        function Ask([string]$Text) {
            if (-not (Open-Launcher)) { return "" }
            Clear-Input; [E2E]::Type($Text); Start-Sleep -Milliseconds 1200
            $n = (Get-Log).Length; $sw = [Diagnostics.Stopwatch]::StartNew()
            [E2E]::Press($VK.Enter)
            Wait-Until { (Get-LogSince $n) -match $gptEnd } 60000 | Out-Null
            $l = Get-LogSince $n; Show-Gpt $l; Write-Host "  送るまで $($sw.ElapsedMilliseconds) ms"
            return $l
        }
        # T7: 設定画面の操作メニューのAIで作る(For は初めのFiles, 拡張子txt)
        $w = Open-SettingsPage 6
        $b = if ($w) { Find-Child $w '^(Create with AI…|AIで作る…)$' } else { $null }
        if ($b) {
            [E2E]::Post($b.Handle, 0x00F5) | Out-Null; Start-Sleep -Milliseconds 1200  # BM_CLICK(ボタンが画面の外でも押せる)
            Save-Shot "T7a AIで作るの窓(操作)" | Out-Null
            Write-Host ("  窓: " + ((Get-AppWindows | ForEach-Object { $_.ToString() }) -join " / "))
            $dlg = Get-AppWindows | Where-Object { $_.Title -match "AI" } | Select-Object -First 1
            if (-not $dlg) { Check "T7 AIで作るの窓が出る" $false; Close-Settings; return }
            $edits = @([E2E]::VisibleChildren($dlg.Handle) | Where-Object { $_.ClassName -eq "Edit" })
            Write-Host ("  窓の欄: " + (($edits | ForEach-Object { "$($_.X),$($_.Y) $($_.Width)x$($_.Height)" }) -join " / "))
            if ($edits.Count -ge 2) {
                Click-Child $edits[0]; [E2E]::Type("txt")
                Click-Child ($edits | Sort-Object Height -Descending | Select-Object -First 1); Start-Sleep -Milliseconds 300
                Set-Clip -Value "ファイルの行数を数えて出す"; [E2E]::Press($VK.V, $VK.Ctrl)
            }
            Start-Sleep -Milliseconds 500
            Save-Shot "T7b 書いたところ" | Out-Null
            $ask = Find-Child $dlg '^(Ask ChatGPT|ChatGPTに聞く)$'
            if ($ask) {
                $n = (Get-Log).Length; Click-Child $ask
                Wait-Until { (Get-LogSince $n) -match $gptEnd } 60000 | Out-Null
                $l = Get-LogSince $n; Show-Gpt $l
                Check "T7 頼む文をChatGPTに送る" ($l -match "sent by")
                Start-Sleep -Seconds 45; Shot-Gpt "T7 ChatGPTの答え(操作)"
            } else { Check "T7 ChatGPTに聞くのボタンがある" $false }
        } else { Check "T7 AIで作るのボタンがある" $false }
        Close-Settings
        # T8: 答えのスクリプトをコピーしたとして, 保存の流れ(コピーは司令塔の作ったもの)
        $script = "# @hikidashi.title Count lines`n# @hikidashi.for file txt`n# @hikidashi.file count-lines.ps1`nparam([string]`$Path)`n(Get-Content -LiteralPath `$Path).Count`n"
        $n = (Get-Log).Length
        Set-Clip -Value $script
        Start-Sleep -Seconds 2
        Save-Corner "T8a 保存するかの通知" | Out-Null
        if (Open-Launcher) {
            Start-Sleep -Milliseconds 800
            Save-Shot "T8b Save as an action の行" | Out-Null
            [E2E]::Press($VK.Enter); Start-Sleep -Milliseconds 1500
        }
        Write-Host ("  " + (((Get-LogSince $n) -split "`n" | Where-Object { $_ -match "ai|save|script" } | Select-Object -Last 5) -join " / "))
        Check "T8 スクリプトのフォルダーに保存する" (Test-Path (Join-Path $scriptDir "count-lines.ps1"))
        Close-Launcher
    }

    # ===== GG: ChatGPTに送る間に, ほかのブラウザーやそのウィンドウを触っても, 余計に送らない
    Run-Section "GG" {
        $gptEnd = "chatgpt: (put the question only|sent by|could not send|copied and opened)"
        # 専用のブラウザー(専用のプロフィール)の窓. 題は会話の名前になるので, 題では探さない
        function Get-GptWins { @(Get-CimInstance Win32_Process -Filter "Name='msedge.exe' OR Name='chrome.exe'" | Where-Object { $_.CommandLine -match [regex]::Escape("\Hikidashi\ChatGPT\") -and $_.CommandLine -notmatch '--type=' } | ForEach-Object { [E2E]::Windows([int]$_.ProcessId) } | Where-Object { $_.Width -gt 300 -and $_.Title }) }
        function Close-GptWins { foreach ($w in Get-GptWins) { Close-Window $w }; Wait-Until { (Get-GptWins).Count -eq 0 } 8000 | Out-Null; Start-Sleep -Milliseconds 1500 }
        function Show-Gpt([string]$l) { Write-Host ("  " + ((($l -split "`n") | Where-Object { $_ -match "chatgpt:" } | ForEach-Object { $_.Trim() }) -join " / ")) }
        # ChatGPTのウィンドウの範囲だけを撮る(最大化していれば画面全体)
        function Shot-Gpt([string]$Name) {
            $w = Get-GptWins | Select-Object -Last 1
            if (-not $w) { Save-Screen $Name | Out-Null; return }
            $r = [E2E]::Rect($w.Handle); $v = [E2E]::VirtualScreen()
            $x1 = [Math]::Max($v[0], $r[0]); $y1 = [Math]::Max($v[1], $r[1]); $x2 = [Math]::Min($v[0] + $v[2], $r[0] + $r[2]); $y2 = [Math]::Min($v[1] + $v[3], $r[1] + $r[3])
            $script:E2EShotNo++
            $path = Join-Path $Out ("{0:D2}_{1}.png" -f $script:E2EShotNo, ($Name -replace '[\\/:*?"<>|\s]', '_'))
            $bmp = New-Object System.Drawing.Bitmap ([int]($x2 - $x1)), ([int]($y2 - $y1))
            try { $g = [System.Drawing.Graphics]::FromImage($bmp); try { $g.CopyFromScreen([int]$x1, [int]$y1, 0, 0, $bmp.Size) } finally { $g.Dispose() }; $bmp.Save($path, [System.Drawing.Imaging.ImageFormat]::Png) } finally { $bmp.Dispose() }
        }
        function Ask([string]$Text) {
            if (-not (Open-Launcher)) { return "" }
            Clear-Input; [E2E]::Type($Text); Start-Sleep -Milliseconds 1200
            $n = (Get-Log).Length; $sw = [Diagnostics.Stopwatch]::StartNew()
            [E2E]::Press($VK.Enter)
            Wait-Until { (Get-LogSince $n) -match $gptEnd } 60000 | Out-Null
            $l = Get-LogSince $n; Show-Gpt $l; Write-Host "  送るまで $($sw.ElapsedMilliseconds) ms"
            return $l
        }
        Close-GptWins
        Get-CimInstance Win32_Process -Filter "Name='msedge.exe' OR Name='chrome.exe'" | Where-Object { $_.CommandLine -match [regex]::Escape("\Hikidashi\ChatGPT\") } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
        Start-Sleep -Seconds 2
        # a: ふだんのEdgeとChromeでChatGPTを開き, 入力欄に字を打っておく
        $mineWins = @()
        $chrome = "C:\Program Files\Google\Chrome\Application\chrome.exe"
        $edge = @("${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe", "$env:ProgramFiles\Microsoft\Edge\Application\msedge.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
        foreach ($b in @(@("chrome", $chrome), @("msedge", $edge))) {
            if (-not (Test-Path $b[1])) { continue }
            $before = @(Get-Process $b[0] -ErrorAction SilentlyContinue | ForEach-Object { [E2E]::Windows($_.Id) } | ForEach-Object { [long]$_.Handle })
            Start-Process $b[1] "--new-window https://chatgpt.com/"
            Start-Sleep -Seconds 9
            $w = Get-Process $b[0] -ErrorAction SilentlyContinue | ForEach-Object { [E2E]::Windows($_.Id) } | Where-Object { $before -notcontains [long]$_.Handle -and $_.Width -gt 300 } | Select-Object -First 1
            if ($w) {
                $mineWins += $w
                [E2E]::Focus($w.Handle) | Out-Null; Start-Sleep -Milliseconds 500
                [E2E]::Click($w.X + [int]($w.Width / 2), $w.Y + [int]($w.Height * 0.55), $false); Start-Sleep -Milliseconds 400
                [E2E]::Type("ふだんの" + $b[0] + "で打った字(送らない)"); Start-Sleep -Milliseconds 500
                Save-Shot "GGa0 ふだんの$($b[0])で打った" @() | Out-Null
            }
        }
        $l = Ask "OKだけ返して(ほかのブラウザーを開いたまま)"
        Check "GGa Hikidashiの質問は送る" ($l -match "sent by")
        foreach ($w in $mineWins) {
            [E2E]::Focus($w.Handle) | Out-Null; Start-Sleep -Milliseconds 600
            Save-Screen "GGa1 そのあとのふだんのブラウザー" | Out-Null
            # 題が会話の名前に変わっていなければ, ふだんのブラウザーでは送っていない
            $now = Get-Process msedge, chrome -ErrorAction SilentlyContinue | ForEach-Object { [E2E]::Windows($_.Id) } | Where-Object { [long]$_.Handle -eq [long]$w.Handle } | Select-Object -First 1
            Write-Host "  ふだんのブラウザーの窓の題: $($now.Title)"
            Check "GGa ふだんのブラウザーのChatGPTは送らない(題がChatGPTのまま)" ($now -and $now.Title -match '^ChatGPT')
        }
        foreach ($w in $mineWins) { Close-Window $w }
        Close-GptWins
    }

    # ===== GGB: Hikidashiが文を入れたあと, 送り終わる前に, そのウィンドウに字を打ち足す(ほかのChatGPTは開かない)
    Run-Section "GGB" {
        $gptEnd = "chatgpt: (put the question only|sent by|could not send|copied and opened)"
        # 専用のブラウザー(専用のプロフィール)の窓. 題は会話の名前になるので, 題では探さない
        function Get-GptWins { @(Get-CimInstance Win32_Process -Filter "Name='msedge.exe' OR Name='chrome.exe'" | Where-Object { $_.CommandLine -match [regex]::Escape("\Hikidashi\ChatGPT\") -and $_.CommandLine -notmatch '--type=' } | ForEach-Object { [E2E]::Windows([int]$_.ProcessId) } | Where-Object { $_.Width -gt 300 -and $_.Title }) }
        function Close-GptWins { foreach ($w in Get-GptWins) { Close-Window $w }; Wait-Until { (Get-GptWins).Count -eq 0 } 8000 | Out-Null; Start-Sleep -Milliseconds 1500 }
        function Show-Gpt([string]$l) { Write-Host ("  " + ((($l -split "`n") | Where-Object { $_ -match "chatgpt:" } | ForEach-Object { $_.Trim() }) -join " / ")) }
        # ChatGPTのウィンドウの範囲だけを撮る(最大化していれば画面全体)
        function Shot-Gpt([string]$Name) {
            $w = Get-GptWins | Select-Object -Last 1
            if (-not $w) { Save-Screen $Name | Out-Null; return }
            $r = [E2E]::Rect($w.Handle); $v = [E2E]::VirtualScreen()
            $x1 = [Math]::Max($v[0], $r[0]); $y1 = [Math]::Max($v[1], $r[1]); $x2 = [Math]::Min($v[0] + $v[2], $r[0] + $r[2]); $y2 = [Math]::Min($v[1] + $v[3], $r[1] + $r[3])
            $script:E2EShotNo++
            $path = Join-Path $Out ("{0:D2}_{1}.png" -f $script:E2EShotNo, ($Name -replace '[\\/:*?"<>|\s]', '_'))
            $bmp = New-Object System.Drawing.Bitmap ([int]($x2 - $x1)), ([int]($y2 - $y1))
            try { $g = [System.Drawing.Graphics]::FromImage($bmp); try { $g.CopyFromScreen([int]$x1, [int]$y1, 0, 0, $bmp.Size) } finally { $g.Dispose() }; $bmp.Save($path, [System.Drawing.Imaging.ImageFormat]::Png) } finally { $bmp.Dispose() }
        }
        function Ask([string]$Text) {
            if (-not (Open-Launcher)) { return "" }
            Clear-Input; [E2E]::Type($Text); Start-Sleep -Milliseconds 1200
            $n = (Get-Log).Length; $sw = [Diagnostics.Stopwatch]::StartNew()
            [E2E]::Press($VK.Enter)
            Wait-Until { (Get-LogSince $n) -match $gptEnd } 60000 | Out-Null
            $l = Get-LogSince $n; Show-Gpt $l; Write-Host "  送るまで $($sw.ElapsedMilliseconds) ms"
            return $l
        }
        Close-GptWins
        Get-CimInstance Win32_Process -Filter "Name='msedge.exe' OR Name='chrome.exe'" | Where-Object { $_.CommandLine -match [regex]::Escape("\Hikidashi\ChatGPT\") } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
        Start-Sleep -Seconds 2
        # b: Hikidashiが文を入れたあと, 送り終わる前に, そのウィンドウに字を打ち足す
        Close-GptWins
        if (Open-Launcher) {
            Clear-Input; [E2E]::Type("OKだけ返して(打ち足しの試し)"); Start-Sleep -Milliseconds 1200
            $n = (Get-Log).Length
            [E2E]::Press($VK.Enter)
            $got = Wait-Until { (Get-LogSince $n) -match "the input box has the question" } 60000
            $gw = Get-GptWins | Select-Object -Last 1
            if ($got -and $gw) {
                [E2E]::Focus($gw.Handle) | Out-Null; Start-Sleep -Milliseconds 300
                [E2E]::Press(0x23, $VK.Ctrl)  # Ctrl+End(入力欄の終わり)
                [E2E]::Type(" 追記(送られてはいけない)")
                Save-Shot "GGb0 打ち足した" @() | Out-Null
            }
            Wait-Until { (Get-LogSince $n) -match "chatgpt: (sent by|could not send|the input box was changed)" } 70000 | Out-Null
            $l = Get-LogSince $n; Show-Gpt $l
            Check "GGb 打ち足したら送らない(押し直しも止める)" ($l -match "the input box was changed")
            Start-Sleep -Seconds 4; Shot-Gpt "GGb1 そのあとのChatGPT"
        }
        Close-GptWins
    }

    # ===== C: 長い質問の2行目(撮影で2行目の字が描かれていなかった. 待てば出るかを見る)
    Run-Section "C" {
        if (Open-Launcher) {
            Clear-Input; [E2E]::Type("c "); Start-Sleep -Milliseconds 800
            [E2E]::Type("このエラーの意味を教えて"); [E2E]::Press($VK.Enter, $VK.Shift); [E2E]::Type("- 手順1")
            Start-Sleep -Milliseconds 600; Save-Shot "C1a 2行目を打って0.6秒" | Out-Null
            Start-Sleep -Milliseconds 2000; Save-Shot "C1b 2.6秒" | Out-Null
            [E2E]::Type("x"); Start-Sleep -Milliseconds 600; Save-Shot "C1c もう1字打った" | Out-Null
            [E2E]::Press($VK.Up); Start-Sleep -Milliseconds 600; Save-Shot "C1d 1行目に移った" | Out-Null
            [E2E]::Press($VK.A, $VK.Ctrl); [E2E]::Press($VK.Back); Start-Sleep -Milliseconds 300
        }
        Close-Launcher
    }

    # ===== N: 届かないサーバーのファイルで止まらない(X49)
    Run-Section "N" {
        if (Open-Launcher) {
            Clear-Input
            Set-Clip -Value "\\10.255.255.1\share\資料.xlsx"
            [E2E]::Press($VK.V, $VK.Ctrl); Start-Sleep -Milliseconds 1200
            Save-Shot "N3a 届かないパスを貼った" | Out-Null
            $n = (Get-Log).Length
            [E2E]::Press($VK.Enter); Start-Sleep -Milliseconds 400
            Save-Shot "N3b Enterの直後(Opening)" | Out-Null
            Start-Sleep -Seconds 3
            Save-Shot "N3c 3秒後" | Out-Null
            Write-Host ("  " + (((Get-LogSince $n) -split "`n" | Where-Object { $_ -match "open|probe|server" } | Select-Object -Last 4) -join " / "))
            Check "N3 開けず, ウィンドウは残る" ([bool](Get-Launcher))
        }
        Close-Launcher
    }
    Check "落ちない" (-not $script:E2EProc.HasExited)
}
catch {
    Check "例外: $_" $false
}
finally {
    Set-ImeOff
    Close-Launcher
    Close-Settings
    if ($script:E2EProc -and -not $script:E2EProc.HasExited) { $script:E2EProc | Stop-Process -Force }
    foreach ($p in $script:Opened) { if ($p -and -not $p.HasExited) { $p | Stop-Process -Force -ErrorAction SilentlyContinue } }
    if ($v0Started -and -not $v0Started.HasExited) { $v0Started | Stop-Process -Force }
    Copy-Item $log (Join-Path $Out "hikidashi.log") -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 800
    # 試し版の設定を始めの状態に戻す
    if ($hadCfg) { robocopy $backup $cfgDir /MIR /NFL /NDL /NJH /NJS /NP | Out-Null; "restored from $backup" }
    Get-Process EXCEL -ErrorAction SilentlyContinue | Where-Object { $script:ExcelBefore -notcontains $_.Id } | Stop-Process -Force -ErrorAction SilentlyContinue
    # 起動したいつものHikidashiを終わらせてから, その設定を戻す
    if ($v0Started -and -not $v0Started.HasExited) { $v0Started | Stop-Process -Force; Start-Sleep -Milliseconds 800 }
    if ($hadV0Cfg) { robocopy $v0Backup $v0CfgDir /MIR /NFL /NDL /NJH /NJS /NP | Out-Null; "restored v0 from $v0Backup" }
}
Write-E2ETimes
"done failed=$($script:E2EFailed)" | Set-Content (Join-Path $Out "done.txt")
