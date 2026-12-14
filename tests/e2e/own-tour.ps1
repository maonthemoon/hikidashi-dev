# 自前のWindowsのPCで, v1の試し版の画面を撮って回る(X62. 判定はほとんどしない. 画像を司令塔が見る).
# ui-tour.ps1と違い, 使う人のPCを書き換えない: 触るのは試し版(%APPDATA%\Hikidashi-v1)の設定のテーマだけで, 最後に戻す.
# ファイル, ブックマーク, スタートメニューは作らず, そのPCにあるものを探す. 画像はHikidashiのウィンドウの周りだけを切り出す.
# PowerShell 5.1で動かす(自前のPCにpwshはない). タスクスケジューラーで, ログインしている画面の側に起動させる.
param(
    [string]$Exe = (Join-Path $env:USERPROFILE "hikidashi-v1\bin\Hikidashi.exe"),
    [string]$Out = (Join-Path $env:USERPROFILE ("hikidashi-v1\tour\" + (Get-Date -Format "yyyyMMdd-HHmmss")))
)

New-Item -ItemType Directory -Force -Path $Out | Out-Null
$env:E2E_SCREENS = $Out
. (Join-Path $PSScriptRoot "e2e-lib.ps1")
$ErrorActionPreference = "Continue"

$cfgDir = Join-Path $env:APPDATA "Hikidashi-v1"
$cfg = Join-Path $cfgDir "config.toml"
$log = Join-Path $cfgDir "hikidashi.log"
$utf8 = New-Object System.Text.UTF8Encoding $false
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

# Hikidashiのウィンドウを全部囲む範囲(周りに少し余白)だけを撮る. ウィンドウがなければ画面全体
function Save-Shot([string]$Name) {
    $ws = @(Get-AppWindows | Where-Object { $_.Width -gt 40 -and $_.Height -gt 20 })
    if ($ws.Count -eq 0) { return (Save-Screen $Name) }
    $v = [E2E]::VirtualScreen()
    $m = 24
    $x1 = [Math]::Max($v[0], ($ws | ForEach-Object { $_.X } | Measure-Object -Minimum).Minimum - $m)
    $y1 = [Math]::Max($v[1], ($ws | ForEach-Object { $_.Y } | Measure-Object -Minimum).Minimum - $m)
    $x2 = [Math]::Min($v[0] + $v[2], ($ws | ForEach-Object { $_.X + $_.Width } | Measure-Object -Maximum).Maximum + $m)
    $y2 = [Math]::Min($v[1] + $v[3], ($ws | ForEach-Object { $_.Y + $_.Height } | Measure-Object -Maximum).Maximum + $m)
    $script:E2EShotNo++
    $safe = ($Name -replace '[\\/:*?"<>|\s]', '_')
    $path = Join-Path $Out ("{0:D2}_{1}.png" -f $script:E2EShotNo, $safe)
    $bmp = New-Object System.Drawing.Bitmap ([int]($x2 - $x1)), ([int]($y2 - $y1))
    try {
        $g = [System.Drawing.Graphics]::FromImage($bmp)
        try { $g.CopyFromScreen([int]$x1, [int]$y1, 0, 0, $bmp.Size) } finally { $g.Dispose() }
        $bmp.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
    }
    finally { $bmp.Dispose() }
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
function Close-Launcher { for ($i = 0; $i -lt 3 -and @(Get-AppWindows).Count -gt 0; $i++) { [E2E]::Press($VK.Esc); Start-Sleep -Milliseconds 300 } }
function Clear-Input { [E2E]::Press($VK.A, $VK.Ctrl); [E2E]::Press($VK.Back); Start-Sleep -Milliseconds 200 }
function Shot-Typed([string]$Text, [string]$Name, [int]$Wait = 1200) {
    if (-not (Open-Launcher)) { Check "$Name ウィンドウが出る" $false; return }
    Clear-Input
    [E2E]::Type($Text)
    Start-Sleep -Milliseconds $Wait
    Save-Shot $Name | Out-Null
}
# 試し版の設定の[ui]のthemeを書き換え, 読み直すのを待つ
function Set-Theme([string]$Theme) {
    $n = (Get-Log).Length
    $text = if (Test-Path $cfg) { [IO.File]::ReadAllText($cfg) } else { "" }
    $line = "theme = `"$Theme`""
    if ($text -match '(?m)^\s*theme\s*=') { $text = [regex]::Replace($text, '(?m)^\s*theme\s*=.*$', $line) }
    elseif ($text -match '(?m)^\[ui\]') { $text = [regex]::Replace($text, '(?m)^\[ui\][ \t\r]*$', "[ui]`n$line") }
    else { $text = $text.TrimEnd() + "`n`n[ui]`n$line`n" }
    [IO.File]::WriteAllText($cfg, $text, $utf8)
    Wait-Until { (Get-LogSince $n) -match "config" } 6000 | Out-Null
    Start-Sleep -Milliseconds 800
}
function Open-Settings {
    if (-not (Open-Launcher)) { return $null }
    Clear-Input
    [E2E]::Type("hikidashi settings")
    Start-Sleep -Milliseconds 800
    [E2E]::Press($VK.Enter)
    if (-not (Wait-Until { [bool](Get-Settings) } 6000)) { return $null }
    Start-Sleep -Milliseconds 800
    return (Get-Settings)
}
function Shot-SettingsPages([string]$Prefix, [int]$Count = 9) {
    $w = Open-Settings
    Check "$Prefix 設定画面が出る" ([bool]$w)
    if (-not $w) { return }
    [E2E]::Click($w.X + 60, $w.Y + 70, $false)
    Start-Sleep -Milliseconds 300
    [E2E]::Press(0x24) # Home
    for ($i = 1; $i -le $Count; $i++) {
        Start-Sleep -Milliseconds 700
        Save-Shot "$Prefix 設定の区分$i" | Out-Null
        [E2E]::Press($VK.Down)
    }
    [E2E]::Press($VK.F4, $VK.Alt)
    Wait-Until { -not (Get-Settings) } 3000 | Out-Null
}
if (-not ("ImeKey" -as [type])) {
    Add-Type -TypeDefinition @"
using System; using System.Runtime.InteropServices;
public static class ImeKey {
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern IntPtr LoadKeyboardLayout(string id, uint flags);
}
"@
}
# 前に出ているウィンドウ(Hikidashi)の入力言語を日本語にして, 日本語入力をオンにする
function Set-ImeOn {
    $hkl = [ImeKey]::LoadKeyboardLayout("00000411", 1)
    [ImeKey]::PostMessage([ImeKey]::GetForegroundWindow(), 0x50, [IntPtr]::Zero, $hkl) | Out-Null
    Start-Sleep -Milliseconds 500
    [E2E]::Press(0x16) # VK_IME_ON
    Start-Sleep -Milliseconds 500
}
function Set-ImeOff { [E2E]::Press(0x1A); Start-Sleep -Milliseconds 300 } # VK_IME_OFF
function Type-Keys([string]$Letters) { foreach ($k in $Letters.ToUpper().ToCharArray()) { [E2E]::Press([byte][char]$k); Start-Sleep -Milliseconds 120 } }

# --- 準備: 動いている試し版だけを止める(いつものHikidashiには触らない)
$exePath = (Resolve-Path $Exe).Path
Get-Process Hikidashi -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exePath } | Stop-Process -Force
Start-Sleep -Milliseconds 800
$firstRun = -not (Test-Path (Join-Path $cfgDir "state.txt"))
$origCfg = if (Test-Path $cfg) { [IO.File]::ReadAllText($cfg) } else { $null }
"first run: $firstRun"

try {
    Start-App $exePath -Ms 2500 | Out-Null
    if ($firstRun) {
        Wait-Until { [bool](Get-Launcher) } 15000 | Out-Null
        Start-Sleep -Milliseconds 800
        Save-Shot "P01 初めての起動(ホットキーを聞く)" | Out-Null
        $l = Get-Launcher
        if ($l -and -not $l.Foreground) { [E2E]::Click($l.X + 400, $l.Y + 30, $false); Start-Sleep -Milliseconds 500 }
        [E2E]::Press($VK.F12, $VK.Ctrl)
        Start-Sleep -Milliseconds 1500
        Save-Shot "P02 ホットキーを押した(自動起動を聞く)" | Out-Null
        $box = Get-AppWindows | Where-Object { $_.ClassName -eq "#32770" } | Select-Object -First 1
        if ($box) { [E2E]::Press($VK.N); Start-Sleep -Milliseconds 800 }
        Save-Shot "P03 自動起動に答えたあと" | Out-Null
        if (Get-Launcher) { [E2E]::Press($VK.F12, $VK.Ctrl); Wait-Until { -not (Get-Launcher) } 3000 | Out-Null }
        $origCfg = if (Test-Path $cfg) { [IO.File]::ReadAllText($cfg) } else { $null }
    }
    Check "索引ができる" (Wait-Until { (Get-Log) -match "user index:" } 60000)
    Start-Sleep -Milliseconds 1500
    Close-Launcher
    Set-Theme "light"

    # --- ライト
    if (Open-Launcher) { Clear-Input; Start-Sleep -Milliseconds 500; Save-Shot "L01 出した(空)" | Out-Null }
    Shot-Typed "excel" "L02 アプリ(excel)"
    Shot-Typed "pdf" "L03 pdf"
    Shot-Typed "xlsx" "L04 xlsx"
    foreach ($k in 1..2) { [E2E]::Press($VK.Down); Start-Sleep -Milliseconds 150 }
    [E2E]::Press($VK.Right); Start-Sleep -Milliseconds 700
    Save-Shot "L05 →のメニュー" | Out-Null
    [E2E]::Press($VK.Left); Start-Sleep -Milliseconds 300
    Shot-Typed "zzqqxx hikidashi" "L06 一致がないときの行"
    Shot-Typed "?" "L07 ?の一覧"
    foreach ($p in 1..3) { [E2E]::Press(0x22); Start-Sleep -Milliseconds 500; Save-Shot "L08 ?の一覧(PageDown $p)" | Out-Null }
    Shot-Typed "= 1200*1.1" "L09 計算"
    Shot-Typed "k " "L10 k(空)" 2500
    Shot-Typed "k chrome" "L11 k chrome" 2000
    Shot-Typed "cb " "L12 クリップボードの履歴"
    Shot-Typed "snap " "L13 保存した結果"
    Shot-Typed "cal " "L14 予定" 6000
    Shot-Typed "dic " "L15 辞書(空)"
    Shot-Typed "ws " "L16 ワークスペース(空)" 1500
    Shot-Typed "ws 確認用" "L17 ワークスペースを保存する行" 1500
    Shot-Typed "c " "L18 長い質問(空)"
    [E2E]::Type("このエラーの意味を教えて"); [E2E]::Press($VK.Enter, $VK.Shift); [E2E]::Type("- 手順1"); Start-Sleep -Milliseconds 600
    Save-Shot "L19 長い質問(2行)" | Out-Null
    [E2E]::Press($VK.A, $VK.Ctrl); [E2E]::Press($VK.Back); Start-Sleep -Milliseconds 200
    Close-Launcher
    if (Open-Launcher) {
        Clear-Input
        $l = Get-Launcher
        [E2E]::Click($l.X + 40, $l.Y + 30, $false); Start-Sleep -Milliseconds 1000
        Save-Shot "L20 モードの印を押した" | Out-Null
        [E2E]::Press($VK.Esc); Start-Sleep -Milliseconds 500
    }

    # 日本語入力(VI1〜VI3)
    Close-Launcher
    if (Open-Launcher) {
        Clear-Input
        Set-ImeOn
        Type-Keys "kaigisitu"
        Start-Sleep -Milliseconds 800
        Save-Shot "I01 かいぎしつ(変換中)" | Out-Null
        [E2E]::Press($VK.Space); Start-Sleep -Milliseconds 800
        Save-Shot "I02 Spaceで変換(候補)" | Out-Null
        [E2E]::Press($VK.Space); Start-Sleep -Milliseconds 800
        Save-Shot "I03 もう一度Space(候補の一覧)" | Out-Null
        [E2E]::Press($VK.Enter); Start-Sleep -Milliseconds 1200
        Save-Shot "I04 Enterで確定" | Out-Null
        Set-ImeOff
        [E2E]::Press($VK.Esc); Start-Sleep -Milliseconds 600
    }
    if (Open-Launcher) {
        Start-Sleep -Milliseconds 400
        Save-Shot "I05 出し直した(前の文字が選ばれている)" | Out-Null
        Set-ImeOn
        Type-Keys "tesuto"
        Start-Sleep -Milliseconds 800
        Save-Shot "I06 選ばれた文字の上で打った(変換中)" | Out-Null
        [E2E]::Press($VK.Enter); Start-Sleep -Milliseconds 600
        [E2E]::Press(0x24); [E2E]::Press($VK.Right); Start-Sleep -Milliseconds 200 # Home, →で1文字目の後ろ
        Type-Keys "naka"
        Start-Sleep -Milliseconds 800
        Save-Shot "I07 文字の途中で打った(変換中)" | Out-Null
        [E2E]::Press($VK.Enter); Start-Sleep -Milliseconds 600
        Save-Shot "I08 途中で確定" | Out-Null
        Set-ImeOff
        Clear-Input
    }

    # ウィンドウを動かす(VW1)
    Close-Launcher
    if (Open-Launcher) {
        Clear-Input
        $l = Get-Launcher
        $x0 = $l.X; $y0 = $l.Y
        [E2E]::Drag($l.X + 300, $l.Y + 30, $l.X + 300 + 240, $l.Y + 30 + 160)
        Start-Sleep -Milliseconds 800
        $l2 = Get-Launcher
        "moved: ($x0,$y0) -> ($($l2.X),$($l2.Y))"
        [E2E]::Type("pdf"); Start-Sleep -Milliseconds 1000
        Save-Shot "W01 動かしたあと続けて打った" | Out-Null
        Clear-Input
    }

    # 設定画面
    Close-Launcher
    Shot-SettingsPages "L21"

    # --- ダーク
    Close-Launcher
    Set-Theme "dark"
    if (Open-Launcher) { Clear-Input; Start-Sleep -Milliseconds 500; Save-Shot "D01 空(ダーク)" | Out-Null }
    Shot-Typed "excel" "D02 アプリ(ダーク)"
    Shot-Typed "xlsx" "D03 xlsx(ダーク)"
    [E2E]::Press($VK.Right); Start-Sleep -Milliseconds 700
    Save-Shot "D04 →のメニュー(ダーク)" | Out-Null
    [E2E]::Press($VK.Left); Start-Sleep -Milliseconds 300
    Shot-Typed "zzqqxx hikidashi" "D05 一致がないときの行(ダーク)"
    Shot-Typed "?" "D06 ?の一覧(ダーク)"
    Shot-Typed "= 1200*1.1" "D07 計算(ダーク)"
    Shot-Typed "k " "D08 k(ダーク)" 2500
    Shot-Typed "cal " "D09 予定(ダーク)" 4000
    Shot-Typed "ws 確認用" "D10 ワークスペース(ダーク)" 1500
    Shot-Typed "c " "D11 長い質問(ダーク)"
    Close-Launcher
    if (Open-Launcher) {
        Clear-Input
        Set-ImeOn
        Type-Keys "kaigi"
        Start-Sleep -Milliseconds 800
        Save-Shot "D12 変換中(ダーク)" | Out-Null
        [E2E]::Press($VK.Space); Start-Sleep -Milliseconds 800
        Save-Shot "D13 候補(ダーク)" | Out-Null
        [E2E]::Press($VK.Esc); [E2E]::Press($VK.Esc); Start-Sleep -Milliseconds 300
        Set-ImeOff
        Clear-Input
    }
    Close-Launcher
    Shot-SettingsPages "D14"
    Check "落ちない" (-not $script:E2EProc.HasExited)
}
catch {
    Check "例外: $_" $false
}
finally {
    Set-ImeOff
    Close-Launcher
    if ($null -ne $origCfg) { [IO.File]::WriteAllText($cfg, $origCfg, $utf8) }
    if ($script:E2EProc -and -not $script:E2EProc.HasExited) { $script:E2EProc | Stop-Process -Force }
}
Write-E2ETimes
Copy-Item $log (Join-Path $Out "hikidashi.log") -ErrorAction SilentlyContinue
"done failed=$($script:E2EFailed)" | Set-Content (Join-Path $Out "done.txt")
