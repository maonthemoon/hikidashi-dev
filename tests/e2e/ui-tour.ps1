# UIのレビュー用に, 初めて使う人の流れで画面を撮って回る(判定はほとんどしない. 画像を人とAIが見る).
#   gh workflow run e2e.yml -R maonthemoon/hikidashi-dev -f ref=main -f script=ui-tour.ps1
# e2e.ps1と同じく%APPDATA%\Hikidashiを消して書き換えるので, 自分のPCでは動かさない.
# 初めての起動(ホットキーを聞く, 自動起動を聞く)から始め, ありそうなデータ(日本語の名前, 同じ名前, 長い名前,
# 深いパス, 長いブックマーク, 同じ名前のアプリ)を置いて撮る. 後半はダークで主な場面を撮り直す.
param([string]$Exe = "out\Hikidashi.exe", [string]$Cases = "")

. (Join-Path $PSScriptRoot "e2e-lib.ps1")
Assert-E2EEnvironment
Select-E2ECases $Cases

$cfgDir = Join-Path $env:APPDATA "Hikidashi"
$cfg = Join-Path $cfgDir "config.toml"
$log = Join-Path $cfgDir "hikidashi.log"
function Get-Log { if (Test-Path $log) { Get-Content $log -Raw } else { "" } }
function Get-LogSince([int]$n) { $l = Get-Log; if ($l.Length -gt $n) { $l.Substring($n) } else { "" } }
function Get-Launcher { Get-AppWindows | Where-Object { $_.Width -ge 300 -and $_.ClassName -ne "tooltips_class32" -and $_.Title -notlike "*settings*" -and $_.Title -notlike "*設定*" -and $_.Title -notlike "*mode buttons*" } | Select-Object -First 1 }
function Get-Settings { Get-AppWindows | Where-Object { $_.Width -ge 500 -and $_.Height -ge 400 } | Select-Object -First 1 }
# 見えていても前に出ていなければ打った文字が届かないので, 前に出るまでホットキーを押す(隠れたらもう一度)
function Open-Launcher {
    Get-Process SystemPropertiesPerformance, SystemPropertiesAdvanced -ErrorAction SilentlyContinue | Stop-Process -Force
    for ($i = 0; $i -lt 4; $i++) {
        $l = Get-Launcher
        if ($l -and $l.Foreground) { return $true }
        [E2E]::Press($VK.F12, $VK.Ctrl)
        Wait-Until { $w = Get-Launcher; $w -and $w.Foreground } 2000 | Out-Null
    }
    $l = Get-Launcher
    if (-not ($l -and $l.Foreground)) {
        Add-Type -Namespace T -Name FG -MemberDefinition '[DllImport("user32.dll")] public static extern System.IntPtr GetForegroundWindow(); [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(System.IntPtr h, out uint p);' -ErrorAction SilentlyContinue
        $fpid = 0; [T.FG]::GetWindowThreadProcessId([T.FG]::GetForegroundWindow(), [ref]$fpid) | Out-Null
        Write-Host ("  前に出ているもの: " + (Get-Process -Id $fpid -ErrorAction SilentlyContinue).ProcessName)
    }
    return [bool]($l -and $l.Foreground)
}
function Close-Launcher { for ($i = 0; $i -lt 3 -and (Get-AppWindows).Count -gt 0; $i++) { [E2E]::Press($VK.Esc); Start-Sleep -Milliseconds 300 } }
function Clear-Input { [E2E]::Press($VK.A, $VK.Ctrl); [E2E]::Press($VK.Back); Start-Sleep -Milliseconds 200 }
# 入力欄を空にして打ち, 結果を待って撮る
function Shot-Typed([string]$Text, [string]$Name, [int]$Wait = 1200) {
    if (-not (Open-Launcher)) { Check "$Name 窓が開く" $false; return }
    Clear-Input
    [E2E]::Type($Text)
    Start-Sleep -Milliseconds $Wait
    Save-Screen $Name | Out-Null
    $l = Get-Launcher
    if (-not ($l -and $l.Foreground)) { Write-Host "  $Name : ランチャーが前に出ていない" }
}
# config.tomlの[ui]のthemeを書き換え, 読み直すのを待つ
function Set-Theme([string]$Theme) {
    $n = (Get-Log).Length
    $text = if (Test-Path $cfg) { Get-Content $cfg -Raw } else { "" }
    $line = "theme = `"$Theme`""
    if ($text -match '(?m)^\s*theme\s*=') { $text = [regex]::Replace($text, '(?m)^\s*theme\s*=.*$', $line) }
    elseif ($text -match '(?m)^\[ui\]') { $text = [regex]::Replace($text, '(?m)^\[ui\][ \t\r]*$', "[ui]`n$line") }
    else { $text = $text.TrimEnd() + "`n[ui]`n$line`n" }
    $text | Set-Content -Encoding utf8NoBOM -NoNewline $cfg
    Wait-Until { (Get-LogSince $n) -match "config" } 6000 | Out-Null
    Start-Sleep -Milliseconds 800
    Check "テーマ $Theme の設定を読める" (-not ((Get-LogSince $n) -match "config error"))
}
# 設定画面を開く(初めて使う人はトレイから開くが, トレイのアイコンの位置が決まらないので語で開く)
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
# 設定画面の左の区分を上から順に撮る
function Shot-SettingsPages([string]$Prefix, [int]$Count = 8) {
    $w = Open-Settings
    Check "$Prefix 設定画面が出る" ([bool]$w)
    if (-not $w) { return }
    [E2E]::Click($w.X + 60, $w.Y + 70, $false)
    Start-Sleep -Milliseconds 300
    [E2E]::Press(0x24) # Home
    for ($i = 1; $i -le $Count; $i++) {
        Start-Sleep -Milliseconds 700
        Save-Screen "$Prefix 設定の区分$i" | Out-Null
        [E2E]::Press($VK.Down)
    }
    [E2E]::Press($VK.F4, $VK.Alt)
    Wait-Until { -not (Get-Settings) } 3000 | Out-Null
}

# --- 準備: 前の状態を消す. state.txtは書かない(初めての起動の質問を出す)
Get-Process Hikidashi -ErrorAction SilentlyContinue | Stop-Process -Force
Remove-Item $cfgDir -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force -Path $cfgDir | Out-Null
"[chatgpt]`nsend_enter = false`n`n[ui]`ntheme = `"light`"`n" | Set-Content -Encoding utf8NoBOM $cfg

# ありそうなファイル(ホームの下は既定で索引に入る)
$docs = Join-Path $env:USERPROFILE "Documents"
$files = @(
    "会議資料\2025年度\定例会議_議事録.docx",
    "会議資料\2024年度\定例会議_議事録.docx",
    "見積\見積書_A社_2025-11.xlsx",
    "見積\見積書_B社_2025-11.xlsx",
    "見積\見積書_A社_2025-10.xlsx",
    "報告\2025年度_第3四半期_開発部_プロジェクト進捗報告書_最終版_レビュー反映済み_v12.pptx",
    "Projects\ClientA\2025\Q3\Design\Review\Final\spec.pdf",
    "Projects\ClientA\2025\Q3\Design\Review\Draft\spec.pdf",
    "Projects\ClientB\2025\Q3\Design\Review\Final\spec.pdf",
    "Projects\ClientA\README.md",
    "Projects\ClientB\README.md",
    "Projects\tools\README.md",
    "経費精算_2025年11月.xlsx",
    "フロアプラン_3F.pdf",
    "メモ.txt"
)
foreach ($f in $files) {
    $p = Join-Path $docs $f
    New-Item -ItemType Directory -Force -Path (Split-Path $p) | Out-Null
    "ui tour" | Set-Content $p
}
$deep = Join-Path $docs "Projects\ClientA\2025\Q3\Design\Review\Final"

# Chromeのブックマーク(長い題名, 同じ題名, 日本語の題名)
$bm = Join-Path $env:LOCALAPPDATA "Google\Chrome\User Data\Default"
New-Item -ItemType Directory -Force -Path $bm | Out-Null
$i = 0
$mk = { param($name, $url) $script:i++; @{ type = "url"; name = $name; url = $url; id = "$script:i"; date_added = "13300000000000000" } }
$children = @(
    (& $mk "Dashboard" "https://example.com/team-a/dashboard"),
    (& $mk "Dashboard" "https://example.org/team-b/dashboard"),
    (& $mk "勤怠管理システム - ログイン" "https://example.com/kintai"),
    (& $mk "Project Alpha - Requirements and Design Specification (Draft) - Shared Workspace - Wiki" "https://example.com/wiki/alpha/requirements-and-design-specification-draft"),
    (& $mk "経費精算の手順 | 社内ポータル" "https://example.com/portal/keihi"),
    (& $mk "GitHub" "https://github.com/")
)
$json = @{ version = 1; roots = @{
    bookmark_bar = @{ type = "folder"; name = "Bookmarks bar"; id = "100"; children = $children }
    other = @{ type = "folder"; name = "Other bookmarks"; id = "101"; children = @() }
    synced = @{ type = "folder"; name = "Mobile bookmarks"; id = "102"; children = @() } } }
($json | ConvertTo-Json -Depth 8) | Set-Content -Encoding utf8NoBOM (Join-Path $bm "Bookmarks")

# 同じ名前のアプリ(スタートメニューのショートカット)
$sm = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"
$ws = New-Object -ComObject WScript.Shell
foreach ($pair in @(@("Notepad", "C:\Windows\System32\notepad.exe"), @("Notepad (Tools)", "C:\Windows\System32\notepad.exe"))) {
    $dir = if ($pair[0] -eq "Notepad") { Join-Path $sm "Tools" } else { $sm }
    New-Item -ItemType Directory -Force -Path $dir | Out-Null
    $s = $ws.CreateShortcut((Join-Path $dir ($pair[0] + ".lnk"))); $s.TargetPath = $pair[1]; $s.Save()
}

# Actionsの環境が出す「System Properties」(ページングファイル)のダイアログを閉じ, 後ろの窓を隠して, 初めて使う人の机の上に近づける
Get-Process SystemPropertiesPerformance, SystemPropertiesAdvanced -ErrorAction SilentlyContinue | Stop-Process -Force
(New-Object -ComObject Shell.Application).MinimizeAll()
Start-Sleep -Milliseconds 800

try {
    # --- 初めての起動
    Start-App $Exe -ReadyWhen { [bool](Get-Launcher) } | Out-Null
    Check "起動して窓が出る" ([bool](Get-Launcher))
    Start-Sleep -Milliseconds 800
    Save-Screen "T01 初めての起動(ホットキーを聞く)" | Out-Null
    $l = Get-Launcher
    if ($l -and -not $l.Foreground) { [E2E]::Click($l.X + 400, $l.Y + 30, $false); Start-Sleep -Milliseconds 500 }
    [E2E]::Press($VK.F12, $VK.Ctrl)
    Start-Sleep -Milliseconds 1500
    Save-Screen "T02 ホットキーを押した(自動起動を聞く)" | Out-Null
    $box = Get-AppWindows | Where-Object { $_.ClassName -eq "#32770" } | Select-Object -First 1
    if ($box) { [E2E]::Press($VK.N); Start-Sleep -Milliseconds 800 }
    Save-Screen "T03 自動起動に答えたあと" | Out-Null
    # 答えた直後にそのまま打つ(初めて使う人がすること). 入力欄にフォーカスが戻らず届かないことがある
    [E2E]::Type("kaigi"); Start-Sleep -Milliseconds 1200
    Save-Screen "T03b 答えた直後に打った(kaigi)" | Out-Null
    [E2E]::Press($VK.Esc); Start-Sleep -Milliseconds 600
    Save-Screen "T03c そのあとEsc" | Out-Null
    # ホットキーで隠して出し直し, 入力欄にフォーカスがある状態にする
    if (Get-Launcher) { [E2E]::Press($VK.F12, $VK.Ctrl); Wait-Until { -not (Get-Launcher) } 3000 | Out-Null }
    Check "ホットキーを登録できる" ((Get-Log) -match "Ctrl\+F12" -or [bool](Get-Launcher))
    Check "索引ができる" (Wait-Until { (Get-Log) -match "user index:" } 30000)
    Start-Sleep -Milliseconds 1500
    Close-Launcher

    # --- 何も知らずに打つ
    if (Open-Launcher) { Start-Sleep -Milliseconds 500; Save-Screen "T04 ホットキーで出した(空)" | Out-Null }
    Shot-Typed "m" "T05 1文字だけ"
    Shot-Typed "kaigi" "T06 ローマ字(kaigi)"
    Shot-Typed "mitsumori" "T07 似た名前(mitsumori)"
    Shot-Typed "readme" "T08 同じ名前(readme)"
    Shot-Typed "spec" "T09 同じ名前で深いパス(spec)"
    Shot-Typed "shinchoku" "T10 長い名前(shinchoku)"
    Shot-Typed "notepad" "T11 同じ名前のアプリ(notepad)"
    Shot-Typed "dashboard" "T12 同じ題名のブックマーク(dashboard)"
    Shot-Typed "project alpha" "T13 長い題名のブックマーク"
    Shot-Typed "zzqqxx" "T14 見つからない"
    Shot-Typed "how to rename many files at once" "T15 文章を打った"

    # 貼る
    if (Open-Launcher) {
        Clear-Input
        Set-Clipboard -Value ('"' + (Join-Path $deep "spec.pdf") + '"')
        [E2E]::Press($VK.V, $VK.Ctrl); Start-Sleep -Milliseconds 1200
        Save-Screen "T16 引用符付きのパスを貼った" | Out-Null
        Clear-Input
        Set-Clipboard -Value "C:\Users\nobody\Documents\missing\file.txt"
        [E2E]::Press($VK.V, $VK.Ctrl); Start-Sleep -Milliseconds 1200
        Save-Screen "T17 ないパスを貼った" | Out-Null
        Clear-Input
        Set-Clipboard -Value $deep
        [E2E]::Press($VK.V, $VK.Ctrl); Start-Sleep -Milliseconds 1200
        Save-Screen "T18 フォルダーのパスを貼った" | Out-Null
    }

    # キーで動かす
    Shot-Typed "xlsx" "T19 xlsx"
    foreach ($k in 1..3) { [E2E]::Press($VK.Down); Start-Sleep -Milliseconds 150 }
    Start-Sleep -Milliseconds 400
    Save-Screen "T20 ↓で3つ下を選んだ" | Out-Null
    [E2E]::Press($VK.Right); Start-Sleep -Milliseconds 700
    Save-Screen "T21 →の操作のメニュー" | Out-Null
    [E2E]::Press($VK.Left); Start-Sleep -Milliseconds 400
    Shot-Typed "kaigi" "T22 Tabの前"
    [E2E]::Press($VK.Tab); Start-Sleep -Milliseconds 1000
    Save-Screen "T23 Tabで入れた" | Out-Null

    # ?の一覧を下まで見る
    Shot-Typed "?" "T24 ?の一覧"
    foreach ($p in 1..4) { [E2E]::Press(0x22); Start-Sleep -Milliseconds 500; Save-Screen "T25 ?の一覧(PageDown $p)" | Out-Null }

    # キーワード
    Shot-Typed "= " "T26 計算(空)"
    [E2E]::Type("1200*1.1"); Start-Sleep -Milliseconds 800
    Save-Screen "T27 計算(1200*1.1)" | Out-Null
    Shot-Typed "k " "T28 kill(空)" 2000
    Shot-Typed "cb " "T29 クリップボードの履歴"
    Shot-Typed "snap " "T30 保存した結果(空)"
    Shot-Typed "cal " "T31 予定(Outlookなし)" 6000
    Shot-Typed "g " "T32 Google(空)"
    [E2E]::Type("hikidashi launcher"); Start-Sleep -Milliseconds 600
    Save-Screen "T33 Google(打った)" | Out-Null
    Shot-Typed "w " "T34 WSL(なし)" 2000
    Shot-Typed "bx " "T35 Box(なし)" 2000
    Shot-Typed "f *.pdf" "T36 ファイルの条件(*.pdf)"
    Shot-Typed "a " "T37 アプリ(空)"

    # 書くウィンドウ
    Shot-Typed "c " "T38 長い質問(空)"
    [E2E]::Type("このエラーの意味を教えて"); [E2E]::Press($VK.Enter, $VK.Shift); [E2E]::Type("- 手順1"); Start-Sleep -Milliseconds 600
    Save-Screen "T39 長い質問(2行)" | Out-Null
    Close-Launcher

    # 隠して出し直す
    Shot-Typed "kaigi" "T40 打ってから"
    [E2E]::Press($VK.Esc); Start-Sleep -Milliseconds 600
    if (Open-Launcher) { Start-Sleep -Milliseconds 600; Save-Screen "T41 隠して出し直した" | Out-Null }

    # マウスだけで
    Close-Launcher
    if (Open-Launcher) {
        Clear-Input
        Start-Sleep -Milliseconds 400
        $l = Get-Launcher
        [E2E]::MoveTo($l.X + 40, $l.Y + 30); Start-Sleep -Milliseconds 800
        Save-Screen "T42 modeの印にマウスを乗せた" | Out-Null
        [E2E]::Click($l.X + 40, $l.Y + 30, $false); Start-Sleep -Milliseconds 1000
        Save-Screen "T43 modeの印を押した" | Out-Null
        [E2E]::Press($VK.Esc); Start-Sleep -Milliseconds 500
    }
    Shot-Typed "readme" "T44 マウス前"
    $l = Get-Launcher
    if ($l) {
        [E2E]::MoveTo($l.X + 300, $l.Y + 160); Start-Sleep -Milliseconds 100; [E2E]::MoveTo($l.X + 305, $l.Y + 165); Start-Sleep -Milliseconds 1500
        Save-Screen "T45 2行目にマウスを乗せた" | Out-Null
        [E2E]::Wheel($l.X + 300, $l.Y + 160, -2); Start-Sleep -Milliseconds 600
        Save-Screen "T46 ホイール" | Out-Null
    }
    Close-Launcher

    # 設定のエラー(書き間違い)
    $orig = Get-Content $cfg -Raw
    $n = (Get-Log).Length
    ($orig.TrimEnd() + "`nthis line has no equals sign`n") | Set-Content -Encoding utf8NoBOM -NoNewline $cfg
    Wait-Until { (Get-LogSince $n) -match "config" } 6000 | Out-Null
    Shot-Typed "kaigi" "T47 設定の書き間違い"
    Close-Launcher
    $orig | Set-Content -Encoding utf8NoBOM -NoNewline $cfg
    Start-Sleep -Milliseconds 1500

    # 設定画面
    Shot-SettingsPages "T48"

    # --- ダークで撮り直す
    Close-Launcher
    Set-Theme "dark"
    if (Open-Launcher) { Clear-Input; Start-Sleep -Milliseconds 500; Save-Screen "D01 空(ダーク)" | Out-Null }
    Shot-Typed "kaigi" "D02 kaigi(ダーク)"
    Shot-Typed "spec" "D03 同じ名前(ダーク)"
    Shot-Typed "notepad" "D04 アプリ(ダーク)"
    Shot-Typed "dashboard" "D05 ブックマーク(ダーク)"
    Shot-Typed "zzqqxx" "D06 見つからない(ダーク)"
    Shot-Typed "xlsx" "D07 xlsx(ダーク)"
    [E2E]::Press($VK.Right); Start-Sleep -Milliseconds 700
    Save-Screen "D08 →のメニュー(ダーク)" | Out-Null
    Shot-Typed "?" "D09 ?の一覧(ダーク)"
    Shot-Typed "= 1200*1.1" "D10 計算(ダーク)"
    Shot-Typed "k " "D11 kill(ダーク)" 2000
    Shot-Typed "cal " "D12 予定(ダーク)" 6000
    Shot-Typed "c " "D13 長い質問(ダーク)"
    Close-Launcher
    if (Open-Launcher) {
        Clear-Input
        $l = Get-Launcher
        [E2E]::Click($l.X + 40, $l.Y + 30, $false); Start-Sleep -Milliseconds 1000
        Save-Screen "D14 modeの印を押した(ダーク)" | Out-Null
        [E2E]::Press($VK.Esc); Start-Sleep -Milliseconds 500
    }
    Close-Launcher
    Shot-SettingsPages "D15" 3
    Check "落ちない" (-not $script:E2EProc.HasExited)
}
catch {
    Check "例外: $_" $false
}

Complete-E2E -Logs @($log, $cfg)
