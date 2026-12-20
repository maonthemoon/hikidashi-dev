# Hikidashi.exeを本物のWindows(GitHub Actionsのwindows-latest)で動かし, 操作の結果を確かめる.
#   pwsh -File tests\e2e\e2e.ps1 -Exe out\Hikidashi.exe [-Cases "2,5,14"]
# %APPDATA%\Hikidashiを消して書き換え, キーとマウスを動かすので, 自分のPCでは動かさない.
# -Cases: 空なら外のサービスに頼るケース(6, 23 ChatGPT)と, 日本語入力を入れるケース(29. 10分ほどかかる)を除いて全部, allなら全部, 番号を並べればその番号だけ(K97)
# 環境変数E2E_PREVIEW_EXE: 試し版(版を1.0.0-e2eにしたビルド)のexe. ケースv54, v55が使う. なければ-Exeと同じフォルダーのpreview\Hikidashi.exe
param([string]$Exe = "out\Hikidashi.exe", [string]$Cases = "")

. (Join-Path $PSScriptRoot "e2e-lib.ps1")
Assert-E2EEnvironment
Select-E2ECases $Cases -External @("6", "23", "29")

# --- 準備: 前の状態を消し, ホットキーと「自動起動を聞いた」を書いておく(初めての起動の質問を出さない)
$cfgDir = Join-Path $env:APPDATA "Hikidashi"
Remove-Item $cfgDir -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force -Path $cfgDir | Out-Null
"hotkey = Ctrl+F12`nautostart_asked = true`n" | Set-Content -Encoding utf8NoBOM (Join-Path $cfgDir "state.txt")
# ChatGPTには送らない(ログインしていない. 貼って入ったのを確かめるところまでを見る. K108)
"[chatgpt]`nauto_send = false`n" | Set-Content -Encoding utf8NoBOM (Join-Path $cfgDir "config.toml")
$log = Join-Path $cfgDir "hikidashi.log"
# Get-Logは, ケースの中ではそのケースの始まりから後のログだけを返す(前のケースの行を拾わないため). 起動時の行を見るときはGet-E2EFullLog
Set-E2ELog $log
function Get-Log { Get-CaseLog }
# ケースの中で開いたブラウザーは, ケースの終わりに閉じる(残ると次のケースの先読みが新しい窓を見つけられない. v1-fallbackの8c)
Set-E2ECaseCleanup -Processes @("msedge", "chrome")
# Actionsのマシンでは, 最初に起動するpowershell.exeが15秒近くかかることがある(v24cの一時的な失敗). ケースの待ちに入らないよう, 先に1回起動しておく
Start-Process powershell.exe -ArgumentList "-NoProfile", "-Command", "exit" -WindowStyle Hidden -Wait -ErrorAction SilentlyContinue

# ランチャーの窓(見えているもの). 設定画面などはタイトルで分ける. パスの吹き出し(K102)は窓の種類で除く
function Get-Launcher { Get-AppWindows | Where-Object { $_.Width -ge 300 -and $_.ClassName -ne "tooltips_class32" -and $_.Title -notlike "*settings*" -and $_.Title -notlike "*設定*" -and $_.Title -notlike "*mode buttons*" } | Select-Object -First 1 }
function Open-Launcher {
    # 起動した直後は窓が出ている(自動起動でないとき). そのままホットキーを押すと閉じるので, 先にEscで閉じる
    $esc = $false
    if (Get-Launcher) { [E2E]::Press($VK.Esc); $esc = $true; Wait-Until { -not (Get-Launcher) } 3000 | Out-Null }
    # 窓がEscとは別の理由(前の操作の終わり)で隠れたとき, 送ったEscが入力の列に残り, ホットキーで出した窓をすぐ閉じることがある(24dの一時的な失敗).
    # Escを送ったときは, 先に処理させてからホットキーを押し, 出たあとも閉じていないかを確かめる
    if ($esc) { Start-Sleep -Milliseconds 300 }
    for ($i = 0; $i -lt 3; $i++) {
        [E2E]::Press($VK.F12, $VK.Ctrl)
        if (Wait-Until { [bool](Get-Launcher) } 3000) {
            if (-not $esc) { return $true }
            Start-Sleep -Milliseconds 250
            if (Get-Launcher) { return $true }
        }
    }
    return $false
}
# 入力欄を空にする(全選択して消す)
function Clear-Input { [E2E]::Press($VK.A, $VK.Ctrl); [E2E]::Press($VK.Back); Start-Sleep -Milliseconds 200 }
# ログのうち, n文字目から後(操作の前に(Get-Log).Lengthを覚えておき, そのあとに出た行だけを見る)
function Get-LogSince([int]$n) { $l = Get-Log; if ($l.Length -gt $n) { $l.Substring($n) } else { "" } }
# 決まった時間だけ待つ代わりに, 済んだと分かったら進む(e2eの時間を縮める. 2026-12-09). 済んだと分からなければ前と同じ$Msまで待つので,
# 待ちが短くなるだけで, 前より早く判定することはない
# ログのファイルが$Quietミリ秒のあいだ増えなくなるまで待つ(最長$Ms)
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
# 打った字の検索が済むまで待つ(最長$Ms). 検索のログ([debug] search_log)の, $n文字目より後の最後のsearch:の行が, 打った字
# (モードの頭の語を除いたものでもよい. 例: "snap abc"の"abc")で, filesがwaitingでなく, 1行目が拡張の読み込み中(Loading…)でなければ済んだとみなし, ログが止まるのを待つ.
# 検索のログを書かない設定や, 検索でない入力(スクリプトの入力など)では, 前と同じく$Msだけ待つ
function Wait-Search([string]$Text, [int]$n, [int]$Ms = 1500) {
    $sw = [Diagnostics.Stopwatch]::StartNew()
    $alts = @($Text)
    $i = $Text.IndexOf(' ')
    if ($i -ge 0 -and $Text.Substring($i + 1).Trim()) { $alts += $Text.Substring($i + 1) }
    $re = 'search: "(?:' + (($alts | ForEach-Object { [regex]::Escape(($_ -replace '\\', '\\' -replace '"', '\"')) }) -join '|') + ')" mode \S+ rows \d+ files (?!waiting)(?![^\r\n]*top "Loading…")'
    $ok = Wait-Until { $last = ((Get-LogSince $n) -split "`n") | Where-Object { $_ -match 'search: "' } | Select-Object -Last 1; [bool]$last -and ($last -match $re) } $Ms
    if ($ok) { Wait-LogQuiet ([Math]::Max(0, $Ms - $sw.ElapsedMilliseconds)) }
    else { $left = $Ms - $sw.ElapsedMilliseconds; if ($left -gt 0) { Start-Sleep -Milliseconds $left } }
}
# 字を打ち, その検索が済むまで待つ(最長$Ms)
function Type-Wait([string]$Text, [int]$Ms) {
    $n = (Get-Log).Length
    [E2E]::Type($Text)
    Wait-Search $Text $n $Ms
}
# config.tomlの[ui]のmode_buttonsを書き換える(K88). $Valueがnullなら行を消す. 書く前の中身を返す
function Set-ModeButtons($Value) {
    $cfg = Join-Path $cfgDir "config.toml"
    $orig = if (Test-Path $cfg) { Get-Content $cfg -Raw } else { "" }
    $out = New-Object System.Collections.Generic.List[string]
    $done = $false
    foreach ($l in ($orig -split "`r?`n")) {
        if ($l -match '^\s*mode_buttons\s*=') { continue }
        $out.Add($l)
        if ($null -ne $Value -and -not $done -and $l.Trim() -eq "[ui]") { $out.Add("mode_buttons = $Value"); $done = $true }
    }
    if ($null -ne $Value -and -not $done) { $out.Add("[ui]"); $out.Add("mode_buttons = $Value") }
    ($out -join "`n") | Set-Content -Encoding utf8NoBOM -NoNewline $cfg
    return $orig
}
# K84: 印をクリックしてボタンを開き, ログのボタンの座標を返す(名前 -> @(x, y). 並びを保つ). 開けなければ$null
function Open-ModeRing {
    $l = Get-Launcher
    if (-not $l) { return $null }
    $n = (Get-Log).Length
    [E2E]::Click($l.X + 40, $l.Y + 30, $false)
    if (-not (Wait-Until { (Get-LogSince $n) -match "mode ring: buttons [^\r\n]+" } 3000)) { return $null }
    $since = Get-LogSince $n
    $script:RingOpen = ([regex]::Match($since, "mode ring: open [^\r\n]*")).Value
    Write-Host ("  " + $script:RingOpen)
    $line = ([regex]::Match($since, "mode ring: buttons ([^\r\n]+)")).Groups[1].Value
    $b = [ordered]@{}
    foreach ($part in $line.Trim().Split("|")) {
        $m = [regex]::Match($part, "^(.+)@(-?\d+),(-?\d+)$")
        if ($m.Success) { $b[$m.Groups[1].Value] = @([int]$m.Groups[2].Value, [int]$m.Groups[3].Value) }
    }
    Start-Sleep -Milliseconds 400
    return $b
}
function Join-Names($b) { if ($b) { ($b.Keys | ForEach-Object { $_ }) -join "|" } else { "" } }
# ボタンをクリックし, pickのログを待つ
function Select-RingButton($b, [string]$Name, [string]$Expect) {
    if (-not $b -or -not $b.Contains($Name)) { return $false }
    $n = (Get-Log).Length
    [E2E]::Click($b[$Name][0], $b[$Name][1], $false)
    return (Wait-Until { (Get-LogSince $n) -match [regex]::Escape($Expect) } 3000)
}
function Restore-Config([string]$Text) { $Text | Set-Content -Encoding utf8NoBOM -NoNewline (Join-Path $cfgDir "config.toml") }
# config.tomlの終わりに足し, 読み直すのを待つ. 足す前の中身を返す(Restore-Configで戻す)
function Add-Config([string]$Text) {
    $cfg = Join-Path $cfgDir "config.toml"
    $orig = if (Test-Path $cfg) { Get-Content $cfg -Raw } else { "" }
    $n = (Get-Log).Length
    ($orig.TrimEnd() + "`n" + $Text) | Set-Content -Encoding utf8NoBOM -NoNewline $cfg
    Wait-Until { (Get-LogSince $n) -match "config" } 6000 | Out-Null
    Start-Sleep -Milliseconds 800
    return $orig
}
# 設定の表(例: [browser])の中の値を書き換えて, 待つ. 表がなければ終わりに足す. 設定画面で保存すると全部の表が書き出されるので,
# Add-Configで同じ表を足すとduplicate keyで読めなくなる(K108のケース6, 23で起きた). 引数は"表|行"(例: "browser|browser = ""chrome""")
function Merge-Config([string[]]$Specs) {
    $cfg = Join-Path $cfgDir "config.toml"
    $orig = if (Test-Path $cfg) { Get-Content $cfg -Raw } else { "" }
    $lines = [System.Collections.Generic.List[string]]::new()
    foreach ($l in ($orig.TrimEnd() -split "`r?`n")) { $lines.Add($l) }
    foreach ($spec in $Specs) {
        $section, $line = $spec -split "\|", 2
        $key = ($line -split "=", 2)[0].Trim()
        $start = -1
        for ($i = 0; $i -lt $lines.Count; $i++) { if ($lines[$i].Trim() -eq "[$section]") { $start = $i; break } }
        if ($start -lt 0) { $lines.Add("[$section]"); $lines.Add($line); continue }
        $end = $lines.Count
        for ($i = $start + 1; $i -lt $lines.Count; $i++) { if ($lines[$i] -match '^\s*\[') { $end = $i; break } }
        for ($i = $end - 1; $i -gt $start; $i--) { if ($lines[$i] -match ('^\s*' + [regex]::Escape($key) + '\s*=')) { $lines.RemoveAt($i) } }
        $lines.Insert($start + 1, $line)
    }
    $n = (Get-Log).Length
    (($lines -join "`n") + "`n") | Set-Content -Encoding utf8NoBOM -NoNewline $cfg
    Wait-Until { (Get-LogSince $n) -match "config" } 6000 | Out-Null
    Start-Sleep -Milliseconds 800
    return $orig
}
# K108: Chromeを閉じてから, 起動しておく(ふだんの使い方. 初めての起動の案内を出さない). 前のケースの隠したウィンドウも消える
$chromeExe = "C:\Program Files\Google\Chrome\Application\chrome.exe"
function Start-WarmChrome {
    Get-Process chrome -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Sleep -Seconds 2
    Start-Process $chromeExe -ArgumentList "--no-first-run", "--no-default-browser-check", "--hide-crash-restore-bubble", "about:blank" | Out-Null
    # 起動に6秒より長くかかると, about:blankのウィンドウが先読みの後に出て, それを先読みのウィンドウとして隠してしまう(T1の2往復目で起きた). 出るまで待つ
    $up = Wait-Until { @(Get-Process chrome -ErrorAction SilentlyContinue | ForEach-Object { [E2E]::Windows($_.Id) } | Where-Object { $_.Title -like "about:blank*" }).Count -gt 0 } 30000
    Write-Host "  Chromeのabout:blankのウィンドウ: $up"
    Start-Sleep -Seconds 2
}
# タイトルにChatGPTを含む, 見えているブラウザーのウィンドウ
function Get-GptWindows { @(Get-Process chrome, msedge -ErrorAction SilentlyContinue | ForEach-Object { [E2E]::Windows($_.Id) } | Where-Object { $_.Title -like "*ChatGPT*" }) }
# ChatGPTへ聞いた処理の終わりのログ(K108の4〜7のどれか)
$gptEnd = "chatgpt: (put the question only|sent by|could not send|copied and opened)"
# K121: ChatGPT専用のブラウザーのプロセス(コマンドラインに専用のプロフィールのフォルダーがある)
# K124: 最大化したウィンドウか(幅が画面の幅の9割より広い)
function Test-Maximized($w) { $sw = [int](Get-CimInstance Win32_VideoController | Select-Object -First 1).CurrentHorizontalResolution; if (-not $sw) { $sw = 1024 }; [bool]($w -and $w.Width -ge [int]($sw * 0.9)) }
function Get-DedicatedPids { @(Get-CimInstance Win32_Process -Filter "Name='chrome.exe' OR Name='msedge.exe'" | Where-Object { $_.CommandLine -and $_.CommandLine -match [regex]::Escape("\Hikidashi\ChatGPT\") } | ForEach-Object { [string]$_.ProcessId }) }
# ブラウザーの本体のウィンドウを全部(隠れているものも): "pid|visible|x|y|w|h|title"
if (-not ("BrowserWins" -as [type])) {
    Add-Type -TypeDefinition @"
using System; using System.Collections.Generic; using System.Runtime.InteropServices; using System.Text;
public static class BrowserWins {
    delegate bool EnumProc(IntPtr h, IntPtr l);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc cb, IntPtr l);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr h, uint cmd);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
    [StructLayout(LayoutKind.Sequential)] struct RECT { public int L, T, R, B; }
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out RECT r);
    public static string[] List() {
        List<string> list = new List<string>();
        EnumWindows(delegate(IntPtr h, IntPtr l) {
            StringBuilder c = new StringBuilder(64); GetClassName(h, c, 64);
            if (c.ToString() != "Chrome_WidgetWin_1" || GetWindow(h, 4) != IntPtr.Zero) return true;
            StringBuilder t = new StringBuilder(256); GetWindowText(h, t, 256);
            if (t.Length == 0) return true;
            uint pid; GetWindowThreadProcessId(h, out pid);
            RECT r; GetWindowRect(h, out r);
            list.Add(pid + "|" + IsWindowVisible(h) + "|" + r.L + "|" + r.T + "|" + (r.R - r.L) + "|" + (r.B - r.T) + "|" + t);
            return true;
        }, IntPtr.Zero);
        return list.ToArray();
    }
}
"@
}
# ブラウザーのブックマーク(e2ebm Example -> https://example.com/)を書く. 初めての起動の案内も出さない(User Data\First Run)
function Set-E2EBookmark([string]$Browser) {
    $ud = if ($Browser -eq "edge") { Join-Path $env:LOCALAPPDATA "Microsoft\Edge\User Data" } else { Join-Path $env:LOCALAPPDATA "Google\Chrome\User Data" }
    $dir = Join-Path $ud "Default"
    New-Item -ItemType Directory -Force -Path $dir | Out-Null
    New-Item -ItemType File -Force -Path (Join-Path $ud "First Run") | Out-Null
    $kids = @(@{ type = "url"; name = "e2ebm Example"; url = "https://example.com/"; id = "931"; date_added = "13300000000000000" })
    $json = @{ version = 1; roots = @{
        bookmark_bar = @{ type = "folder"; name = "Bookmarks bar"; id = "930"; children = $kids }
        other = @{ type = "folder"; name = "Other bookmarks"; id = "933"; children = @() }
        synced = @{ type = "folder"; name = "Mobile bookmarks"; id = "934"; children = @() } } }
    ($json | ConvertTo-Json -Depth 8) | Set-Content -Encoding utf8NoBOM (Join-Path $dir "Bookmarks")
}
# 専用のブラウザーの窓口のタブ(URLの並び)
function Get-DedicatedTabs([string]$Port) {
    $l = try { Invoke-RestMethod "http://127.0.0.1:$Port/json" -TimeoutSec 3 } catch { $null }
    $o = @(); foreach ($t in $l) { if ($t.type -eq "page") { $o += $t.url } }; return ,$o
}
# Hikidashiでブックマークを開き, ふだんのブラウザーの見えるウィンドウに出て, 専用のブラウザーのタブが変わらないかを見る(K121)
function Test-BookmarkBesideChatGpt([string]$Tag, [string]$Port) {
    $before = Get-DedicatedTabs $Port
    $ded = Get-DedicatedPids
    if (-not (Open-Launcher)) { Check "$Tag 窓が開く" $false; return }
    Clear-Input
    [E2E]::Type("e2ebm")
    Start-Sleep -Milliseconds 1500
    [E2E]::Press($VK.Enter)
    $ok = Wait-Until { @([BrowserWins]::List() | Where-Object { $f = $_ -split "\|"; $f[1] -eq "True" -and [int]$f[2] -gt -1000 -and $f[6] -like "*Example Domain*" -and $ded -notcontains $f[0] }).Count -gt 0 } 15000
    Start-Sleep -Milliseconds 500
    $after = Get-DedicatedTabs $Port
    Write-Host ("  専用のブラウザーのタブ: " + ($before -join ", ") + " -> " + ($after -join ", "))
    Write-Host ("  ウィンドウ: " + ([BrowserWins]::List() -join " / "))
    Save-Screen "$Tag ブックマークを開いた" | Out-Null
    Check "$Tag ブックマークはふだんのブラウザーの見えるウィンドウに出る" $ok
    Check "$Tag 専用のブラウザーのタブは変わらない" (($before -join ",") -eq ($after -join ","))
}
function Show-GptLog([string]$l) { Write-Host ("  " + ((($l -split "`n") | Where-Object { $_ -match "chatgpt:|compose:" } | ForEach-Object { $_.Trim() }) -join " / ")) }
# 窓の中の見えている部品のうち, 文字が$Patternに合う1つ目($Classでクラス名を絞る). なければ$null.
# 設定画面の部品は, 足した部品で位置がずれる(v1-alias-move-wsのタブ)ので, 座標ではなく文字で探して押す
function Find-Child($Win, [string]$Pattern, [string]$Class = "") {
    if (-not $Win) { return $null }
    @([E2E]::VisibleChildren($Win.Handle) | Where-Object { ($Class -eq "" -or $_.ClassName -eq $Class) -and $_.Title -match $Pattern }) | Select-Object -First 1
}
function Click-Child($c) { [E2E]::Click([int]($c.X + $c.Width / 2), [int]($c.Y + $c.Height / 2), $false) }
# config.tomlを表の見出しごとの塊に分ける. 1つは @{ Head = 見出しの行(初めの塊は""); Body = 見出しの行を含む塊の全文 }
function Get-TomlBlocks([string]$Text) {
    $blocks = @(); $head = ""; $lines = @()
    foreach ($l in ($Text -split "`r?`n")) {
        if ($l -match '^\s*\[\[?[A-Za-z0-9_.\-" ]+\]\]?\s*$') {
            $blocks += [pscustomobject]@{ Head = $head; Body = ($lines -join "`n") }
            $head = $l.Trim(); $lines = @()
        }
        $lines += $l
    }
    $blocks += [pscustomobject]@{ Head = $head; Body = ($lines -join "`n") }
    return $blocks
}
# $Dropが真を返した塊を除いた全文
function Remove-TomlBlocks([string]$Text, [scriptblock]$Drop) { (@(Get-TomlBlocks $Text | Where-Object { -not (& $Drop $_) } | ForEach-Object { $_.Body }) -join "`n").TrimEnd() + "`n" }
# config.tomlを書き換えて, 読み直すのを待つ(設定のログが出て, ログが止まるまで)
function Write-ConfigWait([string]$Text) {
    $n = (Get-Log).Length
    $Text | Set-Content -Encoding utf8NoBOM -NoNewline (Join-Path $cfgDir "config.toml")
    Wait-Until { (Get-LogSince $n) -match "config" } 6000 | Out-Null
    Wait-LogQuiet 1500 500
}
$reset = { for ($i = 0; $i -lt 3 -and (Get-AppWindows).Count -gt 0; $i++) { [E2E]::Press($VK.Esc); Wait-Until { (Get-AppWindows).Count -eq 0 } 300 | Out-Null } }

try {
    Get-Process Hikidashi -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-App $Exe -ReadyWhen { (Get-Log) -match "hotkey 1 registered" } | Out-Null
    Check "0 起動して落ちない" (-not $script:E2EProc.HasExited)

    # 確認17のV2: 起動した直後の1回目のrestartで, 起動し直す
    Invoke-Case "1 起動直後のrestart" {
        $opened = Open-Launcher
        Check "1 窓が開く" $opened
        if (-not $opened) { return }
        $old = $script:E2EProc
        Type-Wait "restart hikidashi" 500
        [E2E]::Press($VK.Enter)
        $quit = Wait-Until { $old.HasExited } 8000
        Check "1 前のものが終わる" $quit
        $new = $null
        $started = Wait-Until { $script:n = Get-Process Hikidashi -ErrorAction SilentlyContinue | Where-Object { $_.Id -ne $old.Id } | Select-Object -First 1; [bool]$script:n } 8000
        Check "1 新しいものが動いている" $started
        if (-not $started) { return }
        $script:E2EProc = $script:n
        Check "1 ログに quit after" (Wait-Until { (Get-Log) -match "restart: previous Hikidashi quit after" } 8000)
        Check "1 ログに did not quit がない" (-not ((Get-Log) -match "did not quit"))
        Check "1 Hikidashiは1つだけ" (@(Get-Process Hikidashi -ErrorAction SilentlyContinue).Count -eq 1)
        Wait-Until { (Get-Log) -match "(?s)restart: previous Hikidashi quit.*hotkey 1 registered" } 8000 | Out-Null
        Save-Screen "1 起動し直したあと" | Out-Null
    } $reset

    # K74: ?の一覧のアイコンとキーワードのタグ(画像で見る)
    Invoke-Case "2 ?の一覧" {
        $opened = Open-Launcher
        Check "2 窓が開く" $opened
        if (-not $opened) { return }
        Clear-Input
        Type-Wait "?" 800
        Save-Screen "2 ?の一覧" | Out-Null
        Clear-Input
        Type-Wait "? system" 800
        Save-Screen "2 ? system" | Out-Null
        Clear-Input
        Type-Wait "? key" 800
        Save-Screen "2 ? key" | Out-Null
        Check "2 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # K74: 印を付けたまま隠して出し直すと印が残り, Backspace 1回で文字と印が消える(画像で見る)
    Invoke-Case "3 出し直したときの印" {
        $opened = Open-Launcher
        Check "3 窓が開く" $opened
        if (-not $opened) { return }
        Clear-Input
        Type-Wait "= " 300
        Type-Wait "vswr 1.5" 800
        Save-Screen "3 calcで打った" | Out-Null
        [E2E]::Press($VK.Esc)
        Check "3 Escで隠れる" (Wait-Until { -not (Get-Launcher) } 3000)
        $opened = Open-Launcher
        Check "3 出し直せる" $opened
        if (-not $opened) { return }
        Start-Sleep -Milliseconds 600
        Save-Screen "3 出し直した(calcの印と全選択)" | Out-Null
        [E2E]::Press($VK.Back)
        Start-Sleep -Milliseconds 600
        Save-Screen "3 Backspace 1回(空のふつうの入力欄)" | Out-Null
    } $reset

    # 設定画面(K71の足すウィンドウを見るための下調べ. 画像で位置を見る)
    Invoke-Case "4 設定画面" {
        $opened = Open-Launcher
        Check "4 窓が開く" $opened
        if (-not $opened) { return }
        Clear-Input
        Type-Wait "hikidashi settings" 800
        [E2E]::Press($VK.Enter)
        $shown = Wait-Until { [bool](Get-AppWindows | Where-Object { $_.Width -ge 500 -and $_.Height -ge 400 }) } 6000
        Check "4 設定画面が出る" $shown
        if (-not $shown) { return }
        $w = Get-AppWindows | Where-Object { $_.Width -ge 500 -and $_.Height -ge 400 } | Select-Object -First 1
        Write-Host ("  設定画面: " + $w.ToString())
        Start-Sleep -Milliseconds 800
        Save-Screen "4 設定画面" | Out-Null
        # 左の区分の1つ目(General)をクリックしてからEndで最後(Extensions. X30)へ行き, 1つ上のAliasesへ
        [E2E]::Click($w.X + 60, $w.Y + 70, $false)
        Start-Sleep -Milliseconds 300
        [E2E]::Press(0x23) # End
        Start-Sleep -Milliseconds 300
        [E2E]::Press(0x26) # Up
        Start-Sleep -Milliseconds 800
        Save-Screen "4 Aliases" | Out-Null
        # K71: Add → 種類をFileにして, 語とパスを入れてOK
        # v1-alias-move-ws(X52)で一覧の上に種類のタブが入り, Addの位置が下がるので, 見えているAddのボタンを文字で探して押す
        $add = Find-Child $w '^(Add|追加)$' "Button"
        if ($add) { Click-Child $add } else { Write-Host "  Addのボタンが見つからない. 前の位置を押す"; [E2E]::Click($w.X + 234, $w.Y + 525, $false) }
        $ed = Wait-Until { [bool](Get-AppWindows | Where-Object { $_.Title -like "Add alias*" -or $_.Title -like "エイリアスを追加*" }) } 4000
        Check "4 エイリアスを足すウィンドウが出る" $ed
        if ($ed) {
            Start-Sleep -Milliseconds 500
            Save-Screen "4 Add alias(App)" | Out-Null
            [E2E]::Type("mitsumori")
            [E2E]::Press($VK.Tab)
            foreach ($i in 1..3) { [E2E]::Press($VK.Down); Start-Sleep -Milliseconds 150 }
            Start-Sleep -Milliseconds 500
            Save-Screen "4 Add alias(File)" | Out-Null
            [E2E]::Press($VK.Tab)
            Type-Wait "C:\Windows\win.ini" 300
            Save-Screen "4 Add alias(Fileにパス)" | Out-Null
            [E2E]::Press($VK.Enter)
            if (-not (Wait-Until { -not (Get-AppWindows | Where-Object { $_.Title -like "Add alias*" }) } 1500)) {
                $e = Get-AppWindows | Where-Object { $_.Title -like "Add alias*" } | Select-Object -First 1
                Write-Host ("  足すウィンドウ: " + $e.ToString())
                [E2E]::Click($e.X + $e.Width - 75, $e.Y + $e.Height - 35, $false)
            }
            Check "4 足すウィンドウが閉じる" (Wait-Until { -not (Get-AppWindows | Where-Object { $_.Title -like "Add alias*" }) } 3000)
            Start-Sleep -Milliseconds 800
            Save-Screen "4 Aliasesに足した" | Out-Null
            $cfg = Join-Path $cfgDir "config.toml"
            Check "4 設定ファイルにfile = が書かれる" (Wait-Until { (Test-Path $cfg) -and ((Get-Content $cfg -Raw) -match "file = 'C:\\Windows\\win.ini'") } 3000)
        }
        # Searchの区分(4つ目): Homeのあと下へ3つ
        [E2E]::Press(0x24) # Home
        foreach ($i in 1..3) { [E2E]::Press($VK.Down); Start-Sleep -Milliseconds 150 }
        Start-Sleep -Milliseconds 800
        Save-Screen "4 Search(実際のパス)" | Out-Null
        [E2E]::Press($VK.F4, $VK.Alt)
        Start-Sleep -Milliseconds 500
    } $reset

    # K71: ファイルのエイリアスの行と, →のメニュー(画像で見る)
    # K107: エイリアスの語を打つと, 行の1行目(名前)は登録した語
    Invoke-Case "5 ファイルのエイリアス" {
        $cfg = Join-Path $cfgDir "config.toml"
        $orig = if (Test-Path $cfg) { Get-Content $cfg -Raw } else { "" }
        $n = (Get-Log).Length
        ($orig.TrimEnd() + "`n[debug]`nsearch_log = true`n") | Set-Content -Encoding utf8NoBOM -NoNewline $cfg
        Wait-Until { (Get-LogSince $n) -match "config" } 6000 | Out-Null
        Start-Sleep -Milliseconds 800
        $opened = Open-Launcher
        Check "5 窓が開く" $opened
        if (-not $opened) { Restore-Config $orig; return }
        Clear-Input
        $n = (Get-Log).Length
        Type-Wait "mitsumori" 800
        Save-Screen "5 mitsumori" | Out-Null
        $l = Get-LogSince $n
        Write-Host ("  " + ((($l -split "`n") | Where-Object { $_ -match "search: " } | Select-Object -Last 1) -join ""))
        Check "5 1行目の名前は登録した語" ($l -match 'search: "mitsumori" [^\r\n]*top "mitsumori"')
        [E2E]::Press($VK.Right)
        Start-Sleep -Milliseconds 600
        Save-Screen "5 →のメニュー" | Out-Null
        [E2E]::Press($VK.Esc)
        Wait-Until { -not (Get-Launcher) } 3000 | Out-Null
        Restore-Config $orig
        Start-Sleep -Milliseconds 1000
    } $reset

    # 確認18のA6: Ctrl+Vで貼るとウィンドウが消えた. 設定画面を「閉じる」で閉じた直後と, 開かないときの両方で貼る
    Invoke-Case "7 Ctrl+Vで貼る" {
        # 起動した直後に回すと, 初めての起動で出た窓をホットキーが閉じる(k105のe2e). 先に窓を閉じておく
        Start-Sleep -Milliseconds 1500
        & $reset
        Set-Clipboard -Value "mitsumori"
        $opened = Open-Launcher
        Check "7a 窓が開く" $opened
        if (-not $opened) { return }
        Clear-Input
        [E2E]::Press($VK.V, $VK.Ctrl)
        Start-Sleep -Milliseconds 1200
        Check "7a 貼っても窓が残る" ([bool](Get-Launcher))
        Save-Screen "7a 貼った" | Out-Null
        [E2E]::Press($VK.Esc)
        Start-Sleep -Milliseconds 500
        # 設定画面を開き, 下の「Close」で閉じてすぐ出して貼る
        $opened = Open-Launcher
        if (-not $opened) { Check "7b 窓が開く" $false; return }
        Clear-Input
        Type-Wait "hikidashi settings" 800
        [E2E]::Press($VK.Enter)
        $shown = Wait-Until { [bool](Get-AppWindows | Where-Object { $_.Width -ge 500 -and $_.Height -ge 400 }) } 6000
        Check "7b 設定画面が出る" $shown
        if (-not $shown) { return }
        $w = Get-AppWindows | Where-Object { $_.Width -ge 500 -and $_.Height -ge 400 } | Select-Object -First 1
        Start-Sleep -Milliseconds 800
        [E2E]::Click($w.X + $w.Width - 87, $w.Y + $w.Height - 18 - 22, $false)
        Check "7b 設定画面が閉じる" (Wait-Until { -not (Get-AppWindows | Where-Object { $_.Width -ge 500 -and $_.Height -ge 400 }) } 3000)
        Set-Clipboard -Value "mitsumori"
        $opened = Open-Launcher
        Check "7b 窓が開く" $opened
        if (-not $opened) { return }
        Clear-Input
        [E2E]::Press($VK.V, $VK.Ctrl)
        foreach ($t in 1..6) { Start-Sleep -Milliseconds 500; if (-not (Get-Launcher)) { break } }
        $left = [bool](Get-Launcher)
        Check "7b 貼っても窓が残る" $left
        Write-Host ("  前の窓: " + ((Get-AppWindows | ForEach-Object { $_.ToString() }) -join " / "))
        Save-Screen "7b 設定のあと貼った" | Out-Null
    } $reset

    # K86: killの一覧はソフトごとに1行. メモ帳を2つ開いて1行になり, Enterで両方終わる.
    # エクスプローラーは, 固まっていなければフォルダーのウィンドウを閉じるだけで, タスクバーのプロセスは残る
    # v1(11章の8の2. T3): 行は同梱の拡張 kill.js から取る. 終わらせたログは ext: kill の行(explorerの処理の kill: explorer は今のまま)
    Invoke-Case "9 killの一覧" {
        $dir = Join-Path $env:TEMP "e2e-kill"
        New-Item -ItemType Directory -Force -Path $dir | Out-Null
        "alpha" | Set-Content (Join-Path $dir "kill-alpha.txt")
        "beta" | Set-Content (Join-Path $dir "kill-beta.txt")
        Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force
        Start-Process notepad.exe (Join-Path $dir "kill-alpha.txt")
        Start-Process notepad.exe (Join-Path $dir "kill-beta.txt")
        $opened = Wait-Until { @(Get-Process notepad -ErrorAction SilentlyContinue | ForEach-Object { [E2E]::Windows($_.Id) } | Where-Object { $_.Title -like "kill-*" }).Count -ge 2 } 10000
        Check "9 メモ帳のウィンドウが2つ開く" $opened
        $n = @(Get-Process notepad -ErrorAction SilentlyContinue).Count
        Write-Host "  メモ帳のプロセス: $n"
        $opened = Open-Launcher
        Check "9 窓が開く" $opened
        if (-not $opened) { return }
        Clear-Input; [E2E]::Press($VK.Back); Start-Sleep -Milliseconds 200
        $m = (Get-Log).Length
        [E2E]::Type("k ")
        # T1の itemsRefresh: "open". モードに入るたびに一覧を読む. 読み終わるのを待ってからEnter
        Check "9 kに入ると一覧を読む(ext: items kill read on open)" (Wait-Until { (Get-LogSince $m) -match "ext: items kill read on open \d+ rows \d+ms" } 10000)
        Start-Sleep -Milliseconds 500
        Save-Screen "9 kだけの一覧" | Out-Null
        # K87: k だけでEnterを押しても何も終わらせない(kill.js は select: null)
        # ext: kill showing … の行も "ext: kill " で始まるので, Enterの後のログで操作と終了の行だけを見る
        $m = (Get-Log).Length
        [E2E]::Press($VK.Enter)
        Start-Sleep -Milliseconds 1500
        Check "9 kだけのEnterでは何も終わらない" ((@(Get-Process notepad -ErrorAction SilentlyContinue).Count -eq $n) -and -not ((Get-LogSince $m) -match 'ext: action "kill"|ext: kill (ask|kill ended)|kill: confirm'))
        if (-not (Get-Launcher)) { Open-Launcher | Out-Null }
        Clear-Input
        Type-Wait "k kill-beta" 800
        Save-Screen "9 タイトルで探す" | Out-Null
        # モードを抜けてから打ち直す(モードに入ったときに一覧を読む)
        Clear-Input; [E2E]::Press($VK.Back); Start-Sleep -Milliseconds 200
        $m = (Get-Log).Length
        [E2E]::Type("k notepad")
        Wait-Until { (Get-LogSince $m) -match "ext: items kill read on open" } 10000 | Out-Null
        Start-Sleep -Milliseconds 800
        Save-Screen "9 k notepad" | Out-Null
        $m = (Get-Log).Length
        if ($n -ge 2) {
            # K103(R2): 2つ以上のプロセスは, 1回目のEnterでは終わらせず確かめる(T2: 確認を出すかは本体が決める)
            [E2E]::Press($VK.Enter)
            Check "9 1回目のEnterでは確かめ(ログ)" (Wait-Until { (Get-LogSince $m) -match "ext: kill ask kill $n processes" } 3000)
            Start-Sleep -Milliseconds 800
            Check "9 1回目のEnterではメモ帳が残る" (@(Get-Process notepad -ErrorAction SilentlyContinue).Count -eq $n)
            Save-Screen "9 1回目のEnter(確かめ)" | Out-Null
        }
        [E2E]::Press($VK.Enter)
        Check "9 Enterでメモ帳が全部終わる" (Wait-Until { @(Get-Process notepad -ErrorAction SilentlyContinue).Count -eq 0 } 5000)
        Check "9 1行で全部のプロセスを終わらせた" (Wait-Until { (Get-LogSince $m) -match "ext: kill kill ended $n failed 0" } 3000)
        Check "9 終わらせたらランチャーが閉じる(close: true)" (Wait-Until { -not (Get-Launcher) } 3000)
        Write-Host ("  " + (((Get-Log) -split "`n") | Where-Object { $_ -match "kill" }) -join " / ")

        # エクスプローラー: フォルダーのウィンドウを2つ開き, k explorer → Enter
        function Get-FolderWindows { @(Get-Process explorer -ErrorAction SilentlyContinue | ForEach-Object { [E2E]::Windows($_.Id) } | Where-Object { $_.ClassName -eq "CabinetWClass" -or $_.ClassName -eq "ExploreWClass" }) }
        function Get-TrayPid { foreach ($p in @(Get-Process explorer -ErrorAction SilentlyContinue)) { if (@([E2E]::Windows($p.Id) | Where-Object { $_.ClassName -eq "Shell_TrayWnd" }).Count -gt 0) { return $p.Id } }; return 0 }
        Start-Process explorer.exe $dir
        Start-Sleep -Milliseconds 1500
        Start-Process explorer.exe $env:WINDIR
        $two = Wait-Until { (Get-FolderWindows).Count -ge 2 } 10000
        Check "9 フォルダーのウィンドウが2つ開く" $two
        if (-not $two) { return }
        $tray = Get-TrayPid
        Write-Host ("  タスクバーのプロセス: $tray / explorer: " + ((@(Get-Process explorer -ErrorAction SilentlyContinue) | ForEach-Object { $_.Id }) -join ","))
        $opened = Open-Launcher
        Check "9 窓が開く(explorer)" $opened
        if (-not $opened) { return }
        Clear-Input; [E2E]::Press($VK.Back); Start-Sleep -Milliseconds 200
        $m = (Get-Log).Length
        [E2E]::Type("k explorer")
        Wait-Until { (Get-LogSince $m) -match "ext: items kill read on open" } 10000 | Out-Null
        Start-Sleep -Milliseconds 1000
        Save-Screen "9 k explorer" | Out-Null
        [E2E]::Press($VK.Enter)
        Check "9 フォルダーのウィンドウが閉じる" (Wait-Until { (Get-FolderWindows).Count -eq 0 } 5000)
        Check "9 ログに close" ((Get-Log) -match "kill: explorer close 2 folder windows")
        if ($tray -ne 0) {
            Start-Sleep -Milliseconds 1000
            Check "9 タスクバーのプロセスが残る" ([bool](Get-Process -Id $tray -ErrorAction SilentlyContinue))
        } else {
            Write-Host "  タスクバー(Shell_TrayWnd)が見つからないので, 残るかは見ない"
        }
        Save-Screen "9 explorerを閉じたあと" | Out-Null
    } { & $script:reset; Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force }

    # K88: [ui] mode_buttonsの読み書き(ログで見る)と, ?の一覧のBoxのアイコン(箱. 画像で見る)
    Invoke-Case "10 モードのボタンの設定" {
        Check "10 起動時のログに初めの5個" ((Get-E2EFullLog) -match "config: mode buttons file, box, calc, chatgpt, calendar")
        $n = (Get-Log).Length
        $orig = Set-ModeButtons "['file', 'file']"
        Check "10 同じ名前の2回は書き間違い" (Wait-Until { (Get-LogSince $n) -match "config error: [^\r\n]*mode_buttons" } 6000)
        $n = (Get-Log).Length
        Set-ModeButtons "['calc', 'kill']" | Out-Null
        Check "10 calc, killが読める" (Wait-Until { (Get-LogSince $n) -match "config: mode buttons calc, kill" } 6000)
        $n = (Get-Log).Length
        Restore-Config $orig
        Check "10 元に戻すと初めの5個" (Wait-Until { (Get-LogSince $n) -match "config: mode buttons file, box, calc, chatgpt, calendar" } 6000)
        $opened = Open-Launcher
        Check "10 窓が開く" $opened
        if (-not $opened) { return }
        Clear-Input
        Type-Wait "? box" 800
        Save-Screen "10 ? box(Boxのアイコンが箱)" | Out-Null
        Check "10 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # K84: 入力欄の左のmodeの印をクリックすると円弧のボタン. ログの座標でクリックして選ぶ
    Invoke-Case "11 モードのボタン" {
        $opened = Open-Launcher
        Check "11a 窓が開く" $opened
        if (-not $opened) { return }
        Clear-Input
        Start-Sleep -Milliseconds 400
        Save-Screen "11a modeの印(点線)" | Out-Null
        $b = Open-ModeRing
        Check "11b 印のクリックで開く" ([bool]$b)
        if (-not $b) { return }
        Check "11b ボタンの並び(BoxとOutlookなし. K103)" ((Join-Names $b) -eq "All|Files and folders|Calculator|ChatGPT|More")
        Write-Host ("  ボタン: " + (Join-Names $b))
        Save-Screen "11b 円弧のボタン" | Out-Null
        if ($b.Contains("Calculator")) {
            [E2E]::MoveTo($b["Calculator"][0], $b["Calculator"][1])
            Start-Sleep -Milliseconds 400
            Save-Screen "11c Calculatorに乗せた(クレイ色)" | Out-Null
        }
        Check "11c Calculatorを選ぶ" (Select-RingButton $b "Calculator" "mode ring: pick Calculator (mode calc)")
        Type-Wait "0x1F" 800
        Save-Screen "11c calcの印で0x1F" | Out-Null
        $b = Open-ModeRing
        Check "11d calcで開き直す" ($script:RingOpen -match "current=calc")
        Save-Screen "11d Calculatorに✓" | Out-Null
        Check "11d Allを選ぶ" (Select-RingButton $b "All" "mode ring: pick All (mode mode)")
        Start-Sleep -Milliseconds 600
        Save-Screen "11d Allで0x1Fが残る(印はmode)" | Out-Null
        $b = Open-ModeRing
        $n = (Get-Log).Length
        [E2E]::Press($VK.Esc)
        Check "11e Escでボタンだけ閉じる" (Wait-Until { (Get-LogSince $n) -match "mode ring: close esc" } 3000)
        Start-Sleep -Milliseconds 300
        Check "11e ランチャーは出たまま" ([bool](Get-Launcher))
        Clear-Input
        $b = Open-ModeRing
        $n = (Get-Log).Length
        [E2E]::Type("x")
        Check "11f 文字を打つと閉じる" (Wait-Until { (Get-LogSince $n) -match "mode ring: close key" } 3000)
        Start-Sleep -Milliseconds 400
        Save-Screen "11f 入力欄にx" | Out-Null
        Clear-Input
        $b = Open-ModeRing
        Check "11g Moreを選ぶ" (Select-RingButton $b "More" "mode ring: pick More (mode mode)")
        Start-Sleep -Milliseconds 800
        Save-Screen "11g ?の一覧" | Out-Null
        Clear-Input
        Type-Wait "hello" 300
        $b = Open-ModeRing
        Check "11h ChatGPTを選ぶ" (Select-RingButton $b "ChatGPT" "mode ring: pick ChatGPT (mode ChatGPT)")
        Start-Sleep -Milliseconds 800
        Save-Screen "11h 書く窓にhello" | Out-Null
        # 書く窓を閉じ, 出し直してBackspaceで検索に戻す
        [E2E]::Press($VK.Esc)
        Wait-Until { -not (Get-Launcher) } 3000 | Out-Null
        if (-not (Open-Launcher)) { Check "11i 出し直せる" $false; return }
        Start-Sleep -Milliseconds 500
        [E2E]::Press($VK.Back)
        Start-Sleep -Milliseconds 400
        Clear-Input
        $b = Open-ModeRing
        $n = (Get-Log).Length
        [E2E]::Click(5, 700, $false)
        Check "11i 外のクリックでランチャーも隠れる" (Wait-Until { -not (Get-Launcher) } 3000)
        Check "11i ログにclose hide" (Wait-Until { (Get-LogSince $n) -match "mode ring: close hide" } 3000)
        # 置き方: 2個だけなら円弧, 名前の長いものが真ん中なら窓の中
        $n = (Get-Log).Length
        $orig = Set-ModeButtons "[]"
        Wait-Until { (Get-LogSince $n) -match "config: mode buttons \(none\)" } 6000 | Out-Null
        if (-not (Open-Launcher)) { Restore-Config $orig; Check "11j 出し直せる" $false; return }
        Clear-Input
        $b = Open-ModeRing
        Check "11j []ならAllとMoreだけ" ((Join-Names $b) -eq "All|More")
        Check "11j []なら円弧" ($script:RingOpen -match "mode ring: open arc")
        Save-Screen "11j AllとMoreだけ" | Out-Null
        [E2E]::Press($VK.Esc)
        $n = (Get-Log).Length
        Set-ModeButtons "['file', 'snapshot', 'clipboard', 'bookmark', 'kill']" | Out-Null
        Wait-Until { (Get-LogSince $n) -match "config: mode buttons file, snapshot" } 6000 | Out-Null
        Start-Sleep -Milliseconds 300
        $b = Open-ModeRing
        Write-Host ("  ボタン: " + (Join-Names $b))
        Check "11k 名前が長いと窓の中" ($script:RingOpen -match "mode ring: open inside")
        Save-Screen "11k 窓の中に縦に並ぶ" | Out-Null
        # v1(11章の8の2. T3): killのモードの行は同梱の拡張から取る. ボタンで選んでもモードに入り, 一覧を読む.
        # ボタンの名前は本体のキーワードの名前(今は End a process). 計画には Kill とあるので, どちらでも選ぶ
        $killName = if ($b -and $b.Contains("End a process")) { "End a process" } elseif ($b -and $b.Contains("Kill")) { "Kill" } else { "" }
        Check "11k killのボタンがある" ([bool]$killName)
        if ($killName) {
            $n = (Get-Log).Length
            Check "11k killを選ぶ" (Select-RingButton $b $killName "mode ring: pick $killName (mode kill)")
            Check "11k killのモードに入って一覧を読む" (Wait-Until { (Get-LogSince $n) -match "ext: items kill read on open \d+ rows \d+ms" } 10000)
            Start-Sleep -Milliseconds 500
            Save-Screen "11k killの印と一覧" | Out-Null
            Clear-Input
            $b = Open-ModeRing
        }
        Check "11k Clipboard historyを選ぶ" (Select-RingButton $b "Clipboard history" "mode ring: pick Clipboard history (mode clipboard)")
        Start-Sleep -Milliseconds 500
        Save-Screen "11k clipboardの印" | Out-Null
        $n = (Get-Log).Length
        Restore-Config $orig
        Wait-Until { (Get-LogSince $n) -match "config: mode buttons file, box, calc" } 6000 | Out-Null
        Check "11 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # K88: 設定画面KeywordsのMode buttons(5つの枠). クリックでメニュー, ドラッグ, ×, 空の枠に足す
    Invoke-Case "12 モードのボタンの枠" {
        $cfg = Join-Path $cfgDir "config.toml"
        $orig = Get-Content $cfg -Raw
        $opened = Open-Launcher
        Check "12 窓が開く" $opened
        if (-not $opened) { return }
        Clear-Input
        Type-Wait "hikidashi settings" 800
        [E2E]::Press($VK.Enter)
        $shown = Wait-Until { [bool](Get-AppWindows | Where-Object { $_.Width -ge 500 -and $_.Height -ge 400 }) } 6000
        Check "12 設定画面が出る" $shown
        if (-not $shown) { return }
        $w = Get-AppWindows | Where-Object { $_.Width -ge 500 -and $_.Height -ge 400 } | Select-Object -First 1
        Start-Sleep -Milliseconds 800
        # 左の区分の1つ目(General)をクリックしてから下へ2つ(Keywords)
        [E2E]::Click($w.X + 60, $w.Y + 70, $false)
        Start-Sleep -Milliseconds 300
        foreach ($i in 1..2) { [E2E]::Press($VK.Down); Start-Sleep -Milliseconds 150 }
        Start-Sleep -Milliseconds 600
        $n = (Get-Log).Length
        $found = $false
        for ($i = 0; $i -lt 40 -and -not $found; $i++) {
            [E2E]::Press($VK.Tab)
            Start-Sleep -Milliseconds 150
            $found = (Get-LogSince $n) -match "settings: mode slots at"
        }
        Check "12a Tabで枠に来る" $found
        if (-not $found) { [E2E]::Press($VK.F4, $VK.Alt); return }
        Start-Sleep -Milliseconds 400
        $m = [regex]::Matches((Get-LogSince $n), "settings: mode slots at (-?\d+),(-?\d+) (\d+)x(\d+)")
        $m = $m[$m.Count - 1]
        $sx = [int]$m.Groups[1].Value; $sy = [int]$m.Groups[2].Value; $sw = [int]$m.Groups[3].Value; $sh = [int]$m.Groups[4].Value
        Write-Host ("  枠: {0},{1} {2}x{3}" -f $sx, $sy, $sw, $sh)
        $rh = $sh / 5
        function SlotY([int]$i) { [int]($sy + $rh * ($i + 0.5)) }
        $cx = [int]($sx + $sw / 2)
        Save-Screen "12a 5つの枠" | Out-Null
        # 3つ目の枠 → メニューで↑(Calculatorの1つ上のClipboard history) → Enter
        [E2E]::Click($cx, (SlotY 2), $false)
        Start-Sleep -Milliseconds 500
        Save-Screen "12b 3つ目の枠のメニュー" | Out-Null
        [E2E]::Press($VK.Up)
        Start-Sleep -Milliseconds 150
        [E2E]::Press($VK.Enter)
        Check "12b Clipboard historyに変わる" (Wait-Until { (Get-Content $cfg -Raw) -match "mode_buttons = \['file', 'box', 'clipboard', 'chatgpt', 'calendar'\]" } 3000)
        # 5つ目を1つ目の上半分へドラッグ
        [E2E]::Drag($cx, (SlotY 4), $cx, [int]($sy + $rh * 0.25))
        Check "12c ドラッグで一番上へ" (Wait-Until { (Get-Content $cfg -Raw) -match "mode_buttons = \['calendar', 'file', 'box', 'clipboard', 'chatgpt'\]" } 3000)
        # 2つ目の右端の×
        [E2E]::MoveTo($sx + $sw - 14, (SlotY 1))
        Start-Sleep -Milliseconds 400
        Save-Screen "12d 右端の×" | Out-Null
        [E2E]::Click($sx + $sw - 14, (SlotY 1), $false)
        Check "12d ×で消える" (Wait-Until { (Get-Content $cfg -Raw) -match "mode_buttons = \['calendar', 'box', 'clipboard', 'chatgpt'\]" } 3000)
        # 空の5つ目 → Enter(選べる最初のApps)
        [E2E]::Click($cx, (SlotY 4), $false)
        Start-Sleep -Milliseconds 500
        [E2E]::Press($VK.Enter)
        Check "12e 空の枠にAppsを足す" (Wait-Until { (Get-Content $cfg -Raw) -match "mode_buttons = \['calendar', 'box', 'clipboard', 'chatgpt', 'app'\]" } 3000)
        Start-Sleep -Milliseconds 400
        Save-Screen "12e 足したあと" | Out-Null
        [E2E]::Press($VK.F4, $VK.Alt)
        Start-Sleep -Milliseconds 800
        if (Open-Launcher) {
            Clear-Input
            $b = Open-ModeRing
            Check "12f ランチャーのボタンに反映(BoxとOutlookなし. K103)" ((Join-Names $b) -eq "All|Clipboard history|ChatGPT|Apps|More")
            Write-Host ("  ボタン: " + (Join-Names $b))
            Save-Screen "12f ランチャーのボタン" | Out-Null
            [E2E]::Press($VK.Esc)
        } else { Check "12f 出し直せる" $false }
        $n = (Get-Log).Length
        Restore-Config $orig
        Wait-Until { (Get-LogSince $n) -match "config: mode buttons file, box, calc" } 6000 | Out-Null
        Check "12 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # K90: 検索するフォルダーごとに索引を持ち, 変わったフォルダーだけ作り直す. 設定を変えても, 同じフォルダーの索引は作り直さない
    Invoke-Case "13 フォルダーごとの作り直し" {
        $base = "C:\e2e-roots"
        $a = Join-Path $base "A"; $b = Join-Path $base "B"
        foreach ($d in $a, $b) { New-Item -ItemType Directory -Force -Path $d | Out-Null; 1..3 | ForEach-Object { "x" | Set-Content (Join-Path $d "seed$_.txt") } }
        $cfg = Join-Path $cfgDir "config.toml"
        $orig = if (Test-Path $cfg) { Get-Content $cfg -Raw } else { "" }
        $n = (Get-Log).Length
        # 設定画面で保存したあとは[files]がある. あればrootsの行を書き換え, なければ足す
        $line = "roots = ['%USERPROFILE%', '$a', '$b']"
        $text = if ($orig -match '(?m)^\s*roots\s*=') { [regex]::Replace($orig, '(?m)^\s*roots\s*=.*$', $line.Replace('$', '$$')) } else { $orig.TrimEnd() + "`n[files]`n$line`n" }
        $text | Set-Content -Encoding utf8NoBOM -NoNewline $cfg
        $ea = [regex]::Escape("user index: ${a}:"); $eb = [regex]::Escape("user index: ${b}:")
        $both = Wait-Until { $l = Get-LogSince $n; ($l -match $ea) -and ($l -match $eb) } 15000
        Check "13a 足したフォルダーの索引ができる" $both
        $since = Get-LogSince $n
        Check "13b ユーザーフォルダーは作り直さない" (-not ($since -match [regex]::Escape("user index: $($env:USERPROFILE):")))
        Start-Sleep -Milliseconds 1500
        $n = (Get-Log).Length
        "x" | Set-Content (Join-Path $a "e2e-new-k90.txt")
        $gotA = Wait-Until { (Get-LogSince $n) -match $ea } 8000
        Check "13c 変えたフォルダーだけ作り直す" $gotA
        Start-Sleep -Milliseconds 2000
        Check "13d ほかのフォルダーは作り直さない" (-not ((Get-LogSince $n) -match $eb))
        Write-Host ("  " + ((Get-LogSince $n) -split "`r?`n" | Where-Object { $_ -match "user index" }) -join " / ")
        $opened = Open-Launcher
        if ($opened) {
            Clear-Input
            Type-Wait "e2e-new-k90" 1000
            Save-Screen "13 足したファイルを探す" | Out-Null
        }
        Restore-Config $orig
        Start-Sleep -Milliseconds 1500
        Check "13 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # K91: manualで先頭にHikidashi manual. aliasで自分のエイリアスが先頭に並ぶ. alias k91fileで絞ってEnterですぐ開く
    Invoke-Case "14 aliasの一覧とmanual" {
        $dir = "C:\e2e-roots"
        New-Item -ItemType Directory -Force -Path $dir | Out-Null
        $file = Join-Path $dir "k91-alias.txt"
        "k91" | Set-Content $file
        $cfg = Join-Path $cfgDir "config.toml"
        $orig = if (Test-Path $cfg) { Get-Content $cfg -Raw } else { "" }
        $n = (Get-Log).Length
        ($orig.TrimEnd() + "`n[[command]]`nname = `"k91file`"`nfile = '$file'`n[[command]]`nname = `"k91web`"`ntitle = `"Search k91`"`nurl = `"https://example.com/?q={q}`"`n[debug]`nsearch_log = true`n") | Set-Content -Encoding utf8NoBOM -NoNewline $cfg
        Wait-Until { (Get-LogSince $n) -match "config" } 6000 | Out-Null
        Start-Sleep -Milliseconds 800
        Check "14 設定を読める" (-not ((Get-LogSince $n) -match "config error"))
        $opened = Open-Launcher
        Check "14 窓が開く" $opened
        if (-not $opened) { Restore-Config $orig; return }
        Clear-Input
        Type-Wait "manual" 800
        Save-Screen "14a manual" | Out-Null
        Clear-Input
        Type-Wait "alias" 1200
        Save-Screen "14b alias" | Out-Null
        # K109: 前の版のtitle(表示名)は読み捨てる. 1行目は登録した語, 2行目は開くものだけ(Search k91は出ない. 画像で見る)
        $n = (Get-Log).Length
        Type-Wait " k91web" 800
        Save-Screen "14c alias k91web(2行目にSearch k91が出ない)" | Out-Null
        $l = Get-LogSince $n
        Write-Host ("  " + ((($l -split "`n") | Where-Object { $_ -match "search: " } | Select-Object -Last 1)))
        Check "14c エイリアスの行の1行目は登録した語" ($l -match 'search: "[^"\r\n]*k91web" [^\r\n]*top "k91web"')
        Clear-Input
        Type-Wait "alias" 800
        Type-Wait " k91file" 800
        Save-Screen "14d 絞った" | Out-Null
        Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force
        [E2E]::Press($VK.Enter)
        $np = Wait-Until { @(Get-Process notepad -ErrorAction SilentlyContinue | ForEach-Object { [E2E]::Windows($_.Id) } | Where-Object { $_.Title -like "*k91-alias*" }).Count -ge 1 } 10000
        Check "14d Enterでファイルがすぐ開く" $np
        Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force
        Restore-Config $orig
        Start-Sleep -Milliseconds 1000
        Check "14 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # K92: {q}のコマンドは名前だけでEnterしても開かず, 入力欄を`名前 `にして続きを待つ. 続きを打てば開く. {q?}は名前だけですぐ開く
    Invoke-Case "15 {q}は続きを待つ" {
        $dir = "C:\e2e-roots"
        New-Item -ItemType Directory -Force -Path $dir | Out-Null
        "k92" | Set-Content (Join-Path $dir "k92-a.txt")
        "k92" | Set-Content (Join-Path $dir "k92-b.txt")
        $cfg = Join-Path $cfgDir "config.toml"
        $orig = if (Test-Path $cfg) { Get-Content $cfg -Raw } else { "" }
        $n = (Get-Log).Length
        ($orig.TrimEnd() + "`n[[command]]`nname = `"k92req`"`nrun = 'notepad $dir\k92-{q}.txt'`n[[command]]`nname = `"k92opt`"`nrun = 'notepad $dir\k92-b{q?}.txt'`n") | Set-Content -Encoding utf8NoBOM -NoNewline $cfg
        Wait-Until { (Get-LogSince $n) -match "config" } 6000 | Out-Null
        Start-Sleep -Milliseconds 800
        Check "15 設定を読める" (-not ((Get-LogSince $n) -match "config error"))
        $opened = Open-Launcher
        Check "15 窓が開く" $opened
        if (-not $opened) { Restore-Config $orig; return }
        $np = { param($t) @(Get-Process notepad -ErrorAction SilentlyContinue | ForEach-Object { [E2E]::Windows($_.Id) } | Where-Object { $_.Title -like "*$t*" }).Count -ge 1 }
        Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force
        Clear-Input
        Type-Wait "k92req" 800
        [E2E]::Press($VK.Enter)
        Start-Sleep -Milliseconds 1500
        Check "15a 名前だけのEnterでは開かない" (-not (@(Get-Process notepad -ErrorAction SilentlyContinue).Count -ge 1))
        Save-Screen "15a 続きを待つ" | Out-Null
        [E2E]::Press($VK.Enter)
        Start-Sleep -Milliseconds 1500
        Check "15b 空のままEnterしても開かない" (-not (@(Get-Process notepad -ErrorAction SilentlyContinue).Count -ge 1))
        Type-Wait "a" 800
        [E2E]::Press($VK.Enter)
        Check "15c 続きを打つと開く" (Wait-Until { & $np "k92-a" } 10000)
        Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force
        Open-Launcher | Out-Null
        Clear-Input
        Type-Wait "k92opt" 800
        Save-Screen "15d q?" | Out-Null
        [E2E]::Press($VK.Enter)
        Check "15d {q?}は名前だけですぐ開く" (Wait-Until { & $np "k92-b" } 10000)
        Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force
        Restore-Config $orig
        Start-Sleep -Milliseconds 1000
        Check "15 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # K93: [debug] search_log = trueのときだけ, 検索のログ(打つたび, 選んで開いたとき, 選ばずに閉じたとき)を書く
    Invoke-Case "16 検索のログ" {
        $dir = "C:\e2e-roots"
        New-Item -ItemType Directory -Force -Path $dir | Out-Null
        "k93" | Set-Content (Join-Path $dir "k93.txt")
        $cfg = Join-Path $cfgDir "config.toml"
        $orig = if (Test-Path $cfg) { Get-Content $cfg -Raw } else { "" }
        $cmd = "`n[[command]]`nname = `"k93log`"`nrun = 'notepad $dir\k93.txt'`n"
        Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force
        # 設定なし: search:の行を書かない
        $n = (Get-Log).Length
        ($orig.TrimEnd() + $cmd) | Set-Content -Encoding utf8NoBOM -NoNewline $cfg
        Wait-Until { (Get-LogSince $n) -match "config" } 6000 | Out-Null
        Start-Sleep -Milliseconds 800
        $opened = Open-Launcher
        Check "16 窓が開く" $opened
        if (-not $opened) { Restore-Config $orig; return }
        $n = (Get-Log).Length
        Clear-Input
        Type-Wait "k93log" 800
        [E2E]::Press($VK.Esc)
        Wait-Until { -not (Get-Launcher) } 3000 | Out-Null
        Start-Sleep -Milliseconds 500
        Check "16a 設定がなければsearch:の行を書かない" (-not ((Get-LogSince $n) -match "(?m)search: "))
        # 設定あり
        $n = (Get-Log).Length
        ($orig.TrimEnd() + "`n[debug]`nsearch_log = true`n" + $cmd) | Set-Content -Encoding utf8NoBOM -NoNewline $cfg
        Wait-Until { (Get-LogSince $n) -match "config" } 6000 | Out-Null
        Start-Sleep -Milliseconds 800
        Check "16 設定を読める" (-not ((Get-LogSince $n) -match "config error"))
        $opened = Open-Launcher
        if (-not $opened) { Check "16b 窓が開く" $false; Restore-Config $orig; return }
        $n = (Get-Log).Length
        Clear-Input
        Type-Wait "k93log" 800
        [E2E]::Press($VK.Esc)
        Wait-Until { -not (Get-Launcher) } 3000 | Out-Null
        Start-Sleep -Milliseconds 500
        $l = Get-LogSince $n
        Write-Host ("  " + ((($l -split "`n") | Where-Object { $_ -match "search" }) -join " / "))
        Check "16b 打つたびの行" ($l -match 'search: "k93log" mode ')
        Check "16b 選ばずに閉じるとleftの行" ($l -match 'search: left "k93log"')
        Check "16b 上位の行(#1)" ($l -match '(?m)#1 ')
        Check "16b 状態の行" ($l -match 'search state: dict ')
        $opened = Open-Launcher
        if (-not $opened) { Check "16c 窓が開く" $false; Restore-Config $orig; return }
        $n = (Get-Log).Length
        Clear-Input
        Type-Wait "k93log" 800
        [E2E]::Press($VK.Enter)
        Wait-Until { @(Get-Process notepad -ErrorAction SilentlyContinue).Count -ge 1 } 10000 | Out-Null
        Start-Sleep -Milliseconds 500
        $l = Get-LogSince $n
        Write-Host ("  " + ((($l -split "`n") | Where-Object { $_ -match "search" }) -join " / "))
        Check "16c Enterで開くとenterの行(1位を選んだ)" ($l -match 'search: enter "k93log" picked #1 ')
        Check "16c Enterのあとにも状態の行" ($l -match 'search state: dict ')
        # K103(F2): ホームにあるNTUSER.DAT{…}などを出さない
        Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force
        Write-Host ("  ホームのNTUSER: " + ((@(Get-ChildItem -Force $env:USERPROFILE -Filter "NTUSER*" -ErrorAction SilentlyContinue) | Select-Object -First 3 | ForEach-Object { $_.Name }) -join ", "))
        if (Open-Launcher) {
            $n = (Get-Log).Length
            Clear-Input
            Type-Wait "ntuser" 1200
            [E2E]::Press($VK.Esc)
            Wait-Until { -not (Get-Launcher) } 3000 | Out-Null
            Start-Sleep -Milliseconds 500
            $l = Get-LogSince $n
            Write-Host ("  " + ((($l -split "`n") | Where-Object { $_ -match "search|^#" }) -join " / "))
            Check "16d ntuserで検索した(ログ)" ($l -match 'search: "ntuser"')
            Check "16d NTUSER.DATで始まる名前が出ない" (-not ($l -match '"NTUSER\.DAT'))
        } else { Check "16d 窓が開く" $false }
        Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force
        Restore-Config $orig
        Start-Sleep -Milliseconds 1000
        Check "16 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # K102: 同じ名前のファイルは, 2行目のパスの共通のフォルダー名を…にし, 違うフォルダー名を残す. 省略した2行目にマウスを乗せると, 省略しないパスの吹き出し
    Invoke-Case "17 同じ名前のパス" {
        $base = "C:\e2e-roots\k102"
        $dirs = @("ALPHA\2025\eval\result\weekly", "BRAVO\2025\eval\result\weekly", "ALPHA\2024\eval\result\weekly") | ForEach-Object { Join-Path $base $_ }
        foreach ($d in $dirs) { New-Item -ItemType Directory -Force -Path $d | Out-Null; "k102" | Set-Content (Join-Path $d "k102dup.txt") }
        "k102" | Set-Content (Join-Path $dirs[0] "k102solo.txt")
        # K103(V3): 深さの違う同じ名前. 3つのweeklyの形は変わらない
        New-Item -ItemType Directory -Force -Path (Join-Path $base "other") | Out-Null
        "k103" | Set-Content (Join-Path $base "other\k102dup.txt")
        $cfg = Join-Path $cfgDir "config.toml"
        $orig = if (Test-Path $cfg) { Get-Content $cfg -Raw } else { "" }
        $n = (Get-Log).Length
        $line = "roots = ['%USERPROFILE%', '$base']"
        $text = if ($orig -match '(?m)^\s*roots\s*=') { [regex]::Replace($orig, '(?m)^\s*roots\s*=.*$', $line.Replace('$', '$$')) } else { $orig.TrimEnd() + "`n[files]`n$line`n" }
        ($text.TrimEnd() + "`n[debug]`nsearch_log = true`n") | Set-Content -Encoding utf8NoBOM -NoNewline $cfg
        $ea = [regex]::Escape("user index: ${base}:")
        Check "17 索引ができる" (Wait-Until { (Get-LogSince $n) -match $ea } 15000)
        Check "17 設定を読める" (-not ((Get-LogSince $n) -match "config error"))
        Start-Sleep -Milliseconds 800
        $opened = Open-Launcher
        Check "17 窓が開く" $opened
        if (-not $opened) { Restore-Config $orig; return }
        $n = (Get-Log).Length
        Clear-Input
        Type-Wait "k102dup" 1500
        $n17a = $n
        Save-Screen "17a 同じ名前のパス(ライト)" | Out-Null
        # 1行目の2行目(パス)の上にマウスを置いて待つ
        $w = Get-Launcher
        if ($w) {
            $n = (Get-Log).Length
            $x = $w.X + 140; $y = $w.Y + 102
            [E2E]::MoveTo($x - 6, $y); Start-Sleep -Milliseconds 100; [E2E]::MoveTo($x, $y)
            $tip = Wait-Until { (Get-LogSince $n) -match [regex]::Escape("path tip: $base\") } 4000
            Check "17b 省略しないパスの吹き出し(ログ)" $tip
            Write-Host ("  " + ((((Get-LogSince $n) -split "`n") | Where-Object { $_ -match "path tip" }) -join " / "))
            Check "17b 吹き出しの窓が見える" (@(Get-AppWindows | Where-Object { $_.ClassName -eq "tooltips_class32" }).Count -ge 1)
            Save-Screen "17b パスの吹き出し" | Out-Null
            [E2E]::MoveTo($w.X + 300, $w.Y + 30)
            Check "17c 入力欄へ動かすと消える" (Wait-Until { @(Get-AppWindows | Where-Object { $_.ClassName -eq "tooltips_class32" }).Count -eq 0 } 3000)
        }
        else { Check "17b 窓が見つかる" $false }
        # 一覧の行(#1 ...)は選ばずに閉じたとき(search: left)に書かれる
        [E2E]::Press($VK.Esc)
        Wait-Until { -not (Get-Launcher) } 3000 | Out-Null
        Start-Sleep -Milliseconds 500
        $l = Get-LogSince $n17a
        Write-Host ("  " + ((($l -split "`n") | Where-Object { $_ -match "^#\d" }) -join " / "))
        $e = [regex]::Escape('"k102dup.txt" C:\…\')
        Check "17a ALPHA 2025を残して縮める" ($l -match ($e + [regex]::Escape('ALPHA\2025\…\weekly  ')))
        Check "17a BRAVO 2025を残して縮める" ($l -match ($e + [regex]::Escape('BRAVO\2025\…\weekly  ')))
        Check "17a ALPHA 2024を残して縮める" ($l -match ($e + [regex]::Escape('ALPHA\2024\…\weekly  ')))
        Check "17a 深さの違う行はotherだけ残す(K103)" ($l -match ($e + [regex]::Escape('other  ')))
        $opened = Open-Launcher
        Check "17d 窓が開く" $opened
        if (-not $opened) { Restore-Config $orig; return }
        $n = (Get-Log).Length
        Clear-Input
        Type-Wait "k102solo" 1500
        [E2E]::Press($VK.Esc)
        Wait-Until { -not (Get-Launcher) } 3000 | Out-Null
        Start-Sleep -Milliseconds 500
        $l = Get-LogSince $n
        Check "17d 名前が1つだけなら縮めない" ($l -match [regex]::Escape('"k102solo.txt" ' + $dirs[0] + '  '))
        # ダーク: 1行目の一致した字はクレイ色(画像で見る)
        $n = (Get-Log).Length
        $dark = Get-Content $cfg -Raw
        # 設定画面のケースのあとはthemeの行がすでにあるので, あれば書き換える(足すと同じキーが2つになり設定を読めない)
        $dark = if ($dark -match '(?m)^\s*theme\s*=') { [regex]::Replace($dark, '(?m)^\s*theme\s*=.*$', "theme = `"dark`"") } elseif ($dark -match '(?m)^\[ui\]') { [regex]::Replace($dark, '(?m)^\[ui\][ \t\r]*$', "[ui]`ntheme = `"dark`"") } else { $dark.TrimEnd() + "`n[ui]`ntheme = `"dark`"`n" }
        $dark | Set-Content -Encoding utf8NoBOM -NoNewline $cfg
        Wait-Until { (Get-LogSince $n) -match "config" } 6000 | Out-Null
        Start-Sleep -Milliseconds 800
        Check "17e ダークの設定を読める" (-not ((Get-LogSince $n) -match "config error"))
        if (Open-Launcher) {
            Clear-Input
            Type-Wait "k102dup" 1500
            Save-Screen "17e 同じ名前のパス(ダーク. 一致した字はクレイ色)" | Out-Null
        }
        else { Check "17e ダークで窓が開く" $false }
        [E2E]::Press($VK.Esc)
        Restore-Config $orig
        Start-Sleep -Milliseconds 1500
        Check "17 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # K102: 予定は前に読んだもの(calendar.json)をすぐ出し, 読めなくても消さない. 読めなかったら, 次に開いたときに読み直す.
    # Actionsの窓にはOutlookがないので, 読めないときの動きを見る
    Invoke-Case "18 予定の一覧" {
        $cache = Join-Path $cfgDir "calendar.json"
        $now = Get-Date
        $today = $now.Date
        $sec = { param([datetime]$t) [long]($t - [datetime]'1970-01-01').TotalSeconds }
        $endedStart = $now.AddMinutes(-90); if ($endedStart -lt $today) { $endedStart = $today }
        $endedEnd = $now.AddMinutes(-60); if ($endedEnd -le $endedStart) { $endedEnd = $endedStart.AddMinutes(1) }
        $ev = @(
            @{ subject = "k102 yesterday"; location = "Room A"; start = (& $sec $today.AddDays(-1).AddHours(10)); end = (& $sec $today.AddDays(-1).AddHours(11)); all_day = $false; entry_id = "e1" },
            @{ subject = "k102 ended"; location = "Room B"; start = (& $sec $endedStart); end = (& $sec $endedEnd); all_day = $false; entry_id = "e2" },
            @{ subject = "k102 next"; location = "Room C"; start = (& $sec $now.AddMinutes(60)); end = (& $sec $now.AddMinutes(120)); all_day = $false; entry_id = "e3" },
            @{ subject = "k102 tomorrow"; location = "Room D"; start = (& $sec $today.AddDays(1).AddHours(10)); end = (& $sec $today.AddDays(1).AddHours(11)); all_day = $false; entry_id = "e4" },
            @{ subject = "k102 later"; location = "Room E"; start = (& $sec $today.AddDays(3).AddHours(10)); end = (& $sec $today.AddDays(3).AddHours(11)); all_day = $false; entry_id = "e5" },
            @{ subject = "k106 in 10 days"; location = "Room F"; start = (& $sec $today.AddDays(10).AddHours(10)); end = (& $sec $today.AddDays(10).AddHours(11)); all_day = $false; entry_id = "e6" },
            @{ subject = "k106 10 days ago"; location = "Room G"; start = (& $sec $today.AddDays(-10).AddHours(10)); end = (& $sec $today.AddDays(-10).AddHours(11)); all_day = $false; entry_id = "e7" }
        )
        $readAt = [DateTimeOffset]::UtcNow.AddHours(-1).ToUnixTimeSeconds()
        # 予定を持っていない状態から始めるため, 止めてファイルを置き, 起動し直す
        Get-Process Hikidashi -ErrorAction SilentlyContinue | Stop-Process -Force
        Start-Sleep -Milliseconds 500
        (@{ read_at = $readAt; events = $ev } | ConvertTo-Json -Depth 4) | Set-Content -Encoding utf8NoBOM $cache
        $m = (Get-Log).Length
        Start-App $Exe -ReadyWhen { (Get-LogSince $m) -match "hotkey 1 registered" } | Out-Null
        $fail = "calendar: (Outlook is not installed|Could not start or connect to Outlook|Could not read the calendar)"
        $opened = Open-Launcher
        Check "18 窓が開く" $opened
        if (-not $opened) { return }
        $n = (Get-Log).Length
        Clear-Input
        [E2E]::Type("cal ")
        Check "18a 前の予定を読む" (Wait-Until { (Get-LogSince $n) -match "calendar: loaded 7 appointments from the cache" } 5000)
        # v1(11章の8の2. T4): 行は同梱の拡張 calendar.js から取る. 開いた位置のログは T1 の ext: <名前> showing の行(番号は0から. 今の calendar: showing と同じ数え方)
        Check "18a 開いた位置(今日の頭が上, 次の予定を選ぶ)" (Wait-Until { (Get-LogSince $n) -match [regex]::Escape("ext: calendar showing 6 rows (top 1, selected 2)") } 5000)
        Check "18b 読み直して読めなかった" (Wait-Until { (Get-LogSince $n) -match $fail } 15000)
        Start-Sleep -Milliseconds 3000
        $l = Get-LogSince $n
        Write-Host ("  " + ((($l -split "`n") | Where-Object { $_ -match "calendar" }) -join " / "))
        Check "18b 同じ一覧の間は読み直さない" ([regex]::Matches($l, $fail).Count -eq 1)
        Save-Screen "18b 前の予定と下の行(読めなかった)" | Out-Null
        [E2E]::Press($VK.Esc)
        Wait-Until { -not (Get-Launcher) } 3000 | Out-Null
        Start-Sleep -Milliseconds 500
        if (Open-Launcher) {
            $n = (Get-Log).Length
            # 出し直すとモードの印が残るので, 抜けてから入り直す(T2: 拡張のモードに入ったときを「開いた」とする)
            Clear-Input; [E2E]::Press($VK.Back); Start-Sleep -Milliseconds 200
            [E2E]::Type("cal ")
            Check "18c 次に開いたときに読み直す" (Wait-Until { (Get-LogSince $n) -match $fail } 15000)
            Save-Screen "18c 開き直した" | Out-Null
        }
        else { Check "18c 窓が開く" $false }
        [E2E]::Press($VK.Esc)
        Wait-Until { -not (Get-Launcher) } 3000 | Out-Null
        # 前の予定がないとき: 今と同じくOutlook is not availableの行
        Get-Process Hikidashi -ErrorAction SilentlyContinue | Stop-Process -Force
        Start-Sleep -Milliseconds 500
        Remove-Item $cache -Force -ErrorAction SilentlyContinue
        $m = (Get-Log).Length
        Start-App $Exe -ReadyWhen { (Get-LogSince $m) -match "hotkey 1 registered" } | Out-Null
        if (Open-Launcher) {
            $n = (Get-Log).Length
            Clear-Input
            [E2E]::Type("cal ")
            Check "18d 前の予定がなくても読みに行く" (Wait-Until { (Get-LogSince $n) -match $fail } 15000)
            Start-Sleep -Milliseconds 500
            Check "18d ファイルからは読まない" (-not ((Get-LogSince $n) -match "loaded \d+ appointments from the cache"))
            Save-Screen "18d Outlook is not available" | Out-Null
        }
        else { Check "18d 窓が開く" $false }
        Check "18 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # K103(F1, トレイ): 初めての起動で, 自動起動の質問に答えたあと入力欄にフォーカスがある. トレイの吹き出しにホットキー
    Invoke-Case "19 初めての起動のフォーカス" {
        $state = Join-Path $cfgDir "state.txt"
        $origState = Get-Content $state -Raw
        Get-Process Hikidashi -ErrorAction SilentlyContinue | Stop-Process -Force
        Start-Sleep -Milliseconds 500
        "" | Set-Content -Encoding utf8NoBOM $state
        $m = (Get-Log).Length
        Start-App $Exe -ReadyWhen { [bool](Get-Launcher) } | Out-Null
        Start-Sleep -Milliseconds 800
        Save-Screen "19a 初めての起動(ホットキーを聞く)" | Out-Null
        $l = Get-Launcher
        if ($l -and -not $l.Foreground) { [E2E]::Click($l.X + 400, $l.Y + 30, $false); Start-Sleep -Milliseconds 500 }
        [E2E]::Press($VK.F12, $VK.Ctrl)
        $box = Wait-Until { [bool](Get-AppWindows | Where-Object { $_.ClassName -eq "#32770" }) } 5000
        Check "19b 自動起動を聞く" $box
        if ($box) { Start-Sleep -Milliseconds 500; [E2E]::Press($VK.N) }
        Check "19b 質問が閉じる" (Wait-Until { -not (Get-AppWindows | Where-Object { $_.ClassName -eq "#32770" }) } 3000)
        Start-Sleep -Milliseconds 800
        Save-Screen "19c 答えたあと" | Out-Null
        [E2E]::Press($VK.Esc)
        Check "19c 答えたあとEscで隠れる(入力欄にフォーカス)" (Wait-Until { -not (Get-Launcher) } 3000)
        Check "19d トレイの吹き出しに版とホットキー" (Wait-Until { (Get-LogSince $m) -match 'tray: tip "Hikidashi [0-9][^"]* \(Ctrl\+F12\)"' } 3000)
        Write-Host ("  " + ((((Get-LogSince $m) -split "`n") | Where-Object { $_ -match "tray:" }) -join " / "))
        if (-not ((Get-Content $state -Raw) -match "Ctrl\+F12")) { $origState | Set-Content -Encoding utf8NoBOM -NoNewline $state }
        Check "19 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # K103(G1, G3, G4, G7): 下の案内の行と左の印(画像で見る), WSLとBoxがないときの行(検索のログで見る)
    Invoke-Case "20 案内の行と入っていないもの" {
        $cfg = Join-Path $cfgDir "config.toml"
        $orig = if (Test-Path $cfg) { Get-Content $cfg -Raw } else { "" }
        $n = (Get-Log).Length
        ($orig.TrimEnd() + "`n[debug]`nsearch_log = true`n") | Set-Content -Encoding utf8NoBOM -NoNewline $cfg
        Wait-Until { (Get-LogSince $n) -match "config" } 6000 | Out-Null
        Start-Sleep -Milliseconds 800
        $opened = Open-Launcher
        Check "20 窓が開く" $opened
        if (-not $opened) { Restore-Config $orig; return }
        Clear-Input
        Start-Sleep -Milliseconds 600
        Save-Screen "20a 空(All ▾と下の案内)" | Out-Null
        Type-Wait "kaigi" 1000
        Save-Screen "20b kaigi(下の案内)" | Out-Null
        Clear-Input
        Type-Wait "= " 300
        Type-Wait "1+2" 800
        Save-Screen "20c 計算(calc =の印と下の案内)" | Out-Null
        $n = (Get-Log).Length
        [E2E]::Press($VK.S, $VK.Ctrl)
        Check "20c Ctrl+Sで保存" (Wait-Until { (Get-LogSince $n) -match 'snapshot: saved "(= )?1\+2" \(\d+ rows\)' } 3000)
        Start-Sleep -Milliseconds 300
        Save-Screen "20c 保存した(下の帯に結果)" | Out-Null
        # K110: snap の一覧の1行目は「入力 → 1行目の結果」
        Clear-Input; [E2E]::Press($VK.Back); Start-Sleep -Milliseconds 200
        $n = (Get-Log).Length
        Type-Wait "snap " 1000
        Save-Screen "20h snap(1行目に結果)" | Out-Null
        $l = Get-LogSince $n
        Write-Host ("  " + ((($l -split "`n") | Where-Object { $_ -match "search: " }) -join " / "))
        Check "20h snap の1行目は 1+2 → 3" ($l -match 'mode snap rows \d+ [^\r\n]*top "1\+2 \u2192 3"')
        Clear-Input; [E2E]::Press($VK.Back); Start-Sleep -Milliseconds 200
        Type-Wait "zzqqxx" 1000
        Save-Screen "20g 一致なし(下の案内はAsk ChatGPT)" | Out-Null
        Clear-Input; [E2E]::Press($VK.Back); Start-Sleep -Milliseconds 200
        Type-Wait "k " 1500
        Save-Screen "20d kill(kill kの印)" | Out-Null
        Clear-Input; [E2E]::Press($VK.Back); Start-Sleep -Milliseconds 200
        $wsl = (Get-E2EFullLog) -match "wsl index: Some"
        $n = (Get-Log).Length
        Type-Wait "w " 1200
        Save-Screen "20e w (WSL)" | Out-Null
        $l = Get-LogSince $n
        Write-Host ("  WSLの索引あり: $wsl / " + ((($l -split "`n") | Where-Object { $_ -match "search: " }) -join " / "))
        Check "20e w の1行目(入っていないか, 打つ案内)" ($l -match 'mode wsl rows 1 [^\r\n]*top "(WSL is not installed|Type a name to search)"')
        Clear-Input; [E2E]::Press($VK.Back); Start-Sleep -Milliseconds 200
        $n = (Get-Log).Length
        Type-Wait "bx " 1200
        Save-Screen "20f bx (Boxなし)" | Out-Null
        $l = Get-LogSince $n
        Write-Host ("  " + ((($l -split "`n") | Where-Object { $_ -match "search: " }) -join " / "))
        Check "20f bx の1行目はBox Drive was not found" ($l -match 'mode box rows 1 [^\r\n]*top "Box Drive was not found"')
        [E2E]::Press($VK.Esc)
        Wait-Until { -not (Get-Launcher) } 3000 | Out-Null
        Restore-Config $orig
        Start-Sleep -Milliseconds 1000
        Check "20 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # K103(V1, V2, V4): 同じ題名のブックマークにホスト(検索のログ). 選んだ行の縦棒とダークの選んだ行(画像で見る)
    Invoke-Case "21 選んだ行と同じ題名のブックマーク" {
        $bm = Join-Path $env:LOCALAPPDATA "Google\Chrome\User Data\Default"
        New-Item -ItemType Directory -Force -Path $bm | Out-Null
        $bmFile = Join-Path $bm "Bookmarks"
        $origBm = if (Test-Path $bmFile) { Get-Content $bmFile -Raw } else { $null }
        $kids = @(
            @{ type = "url"; name = "Dashboard"; url = "https://team-a.example.com/dashboard"; id = "901"; date_added = "13300000000000000" },
            @{ type = "url"; name = "Dashboard"; url = "https://team-b.example.com/dashboard"; id = "902"; date_added = "13300000000000000" }
        )
        $json = @{ version = 1; roots = @{
            bookmark_bar = @{ type = "folder"; name = "Bookmarks bar"; id = "900"; children = $kids }
            other = @{ type = "folder"; name = "Other bookmarks"; id = "903"; children = @() }
            synced = @{ type = "folder"; name = "Mobile bookmarks"; id = "904"; children = @() } } }
        ($json | ConvertTo-Json -Depth 8) | Set-Content -Encoding utf8NoBOM $bmFile
        $cfg = Join-Path $cfgDir "config.toml"
        $orig = if (Test-Path $cfg) { Get-Content $cfg -Raw } else { "" }
        $n = (Get-Log).Length
        ($orig.TrimEnd() + "`n[debug]`nsearch_log = true`n") | Set-Content -Encoding utf8NoBOM -NoNewline $cfg
        Wait-Until { (Get-LogSince $n) -match "config" } 6000 | Out-Null
        Start-Sleep -Milliseconds 800
        $opened = Open-Launcher
        Check "21 窓が開く" $opened
        if (-not $opened) { Restore-Config $orig; return }
        $n = (Get-Log).Length
        Clear-Input
        Type-Wait "dashboard" 1200
        [E2E]::Press($VK.Down)
        Start-Sleep -Milliseconds 400
        Save-Screen "21a 同じ題名のブックマーク(2行目を選んだ. ライト)" | Out-Null
        [E2E]::Press($VK.Esc)
        Wait-Until { -not (Get-Launcher) } 3000 | Out-Null
        Start-Sleep -Milliseconds 500
        $l = Get-LogSince $n
        Write-Host ("  " + ((($l -split "`n") | Where-Object { $_ -match "^#\d" }) -join " / "))
        Check "21a 1つ目のホスト" ($l -match '(?m)^#\d+ (bookmark )?"Dashboard" [^\r\n]*team-a\.example\.com')
        Check "21a 2つ目のホスト" ($l -match '(?m)^#\d+ (bookmark )?"Dashboard" [^\r\n]*team-b\.example\.com')
        # ダーク
        $n = (Get-Log).Length
        $dark = Get-Content $cfg -Raw
        $dark = if ($dark -match '(?m)^\s*theme\s*=') { [regex]::Replace($dark, '(?m)^\s*theme\s*=.*$', "theme = `"dark`"") } elseif ($dark -match '(?m)^\[ui\]') { [regex]::Replace($dark, '(?m)^\[ui\][ \t\r]*$', "[ui]`ntheme = `"dark`"") } else { $dark.TrimEnd() + "`n[ui]`ntheme = `"dark`"`n" }
        $dark | Set-Content -Encoding utf8NoBOM -NoNewline $cfg
        Wait-Until { (Get-LogSince $n) -match "config" } 6000 | Out-Null
        Start-Sleep -Milliseconds 800
        Check "21b ダークの設定を読める" (-not ((Get-LogSince $n) -match "config error"))
        if (Open-Launcher) {
            Clear-Input
            Type-Wait "dashboard" 1200
            [E2E]::Press($VK.Down)
            Start-Sleep -Milliseconds 400
            Save-Screen "21b 同じ題名のブックマーク(2行目を選んだ. ダーク)" | Out-Null
            [E2E]::Press($VK.Esc)
        } else { Check "21b 窓が開く" $false }
        Restore-Config $orig
        if ($null -ne $origBm) { $origBm | Set-Content -Encoding utf8NoBOM -NoNewline $bmFile } else { Remove-Item $bmFile -Force -ErrorAction SilentlyContinue }
        Start-Sleep -Milliseconds 1000
        Check "21 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # X16(v1の11章の1): 行の種類と→のメニュー. [debug] search_logのとき, →のメニューを出すと
    # `menu: "<名前>" kind=<種類> items=<項目を | でつないだもの>`の1行が出る(行の先頭は時刻). 項目は種類で分ける前(v0.2.27)と同じ
    Invoke-Case "v22 行の種類と→のメニュー" {
        $base = "C:\e2e-roots\v1kind"
        New-Item -ItemType Directory -Force -Path (Join-Path $base "v1kinddir") | Out-Null
        "v1" | Set-Content (Join-Path $base "v1kindfile.txt")
        $cfg = Join-Path $cfgDir "config.toml"
        $orig = if (Test-Path $cfg) { Get-Content $cfg -Raw } else { "" }
        $n = (Get-Log).Length
        $line = "roots = ['%USERPROFILE%', '$base']"
        $text = if ($orig -match '(?m)^\s*roots\s*=') { [regex]::Replace($orig, '(?m)^\s*roots\s*=.*$', $line.Replace('$', '$$')) } else { $orig.TrimEnd() + "`n[files]`n$line`n" }
        ($text.TrimEnd() + "`n[debug]`nsearch_log = true`n") | Set-Content -Encoding utf8NoBOM -NoNewline $cfg
        $ea = [regex]::Escape("user index: ${base}:")
        Check "v22 索引ができる" (Wait-Until { (Get-LogSince $n) -match $ea } 15000)
        Check "v22 設定を読める" (-not ((Get-LogSince $n) -match "config error"))
        Start-Sleep -Milliseconds 800
        # 打って→を押し, 出たmenu:の行を返す(出なければ空). メニューと窓はEscで閉じる
        function Get-MenuLine([string]$Text, [string]$Shot) {
            if (-not (Open-Launcher)) { return "" }
            Clear-Input
            Type-Wait $Text 1500
            $m = (Get-Log).Length
            [E2E]::Press($VK.Right)
            Wait-Until { (Get-LogSince $m) -match "(?m)^\d+ menu: " } 3000 | Out-Null
            Start-Sleep -Milliseconds 300
            Save-Screen "v22 $Shot" | Out-Null
            $got = ([regex]::Match((Get-LogSince $m), '(?m)(?<=^\d+ )menu: [^\r\n]*')).Value
            Write-Host "  $Shot -> $got"
            [E2E]::Press($VK.Esc); Start-Sleep -Milliseconds 300
            [E2E]::Press($VK.Esc)
            Wait-Until { -not (Get-Launcher) } 3000 | Out-Null
            Start-Sleep -Milliseconds 300
            return $got
        }
        $wsl = '( \| Copy WSL path)?'
        $l = Get-MenuLine "v1kindfile" "索引のファイル"
        Check "v22a 索引のファイルはfile, 項目は今と同じ" ($l -match ('^menu: "v1kindfile\.txt" kind=file items=Copy file \| Open with… \| Open folder \| Copy path' + $wsl + '$'))
        $l = Get-MenuLine "v1kinddir" "索引のフォルダー"
        Check "v22b 索引のフォルダーはfolder, 項目は今と同じ" ($l -match ('^menu: "v1kinddir" kind=folder items=Copy file \| Copy path' + $wsl + '$'))
        $l = Get-MenuLine "$base\v1kinddir" "貼ったパスのフォルダー"
        Check "v22c 貼ったパスのフォルダーはfolder" ($l -match ('^menu: "v1kinddir" kind=folder items=Copy file \| Copy path' + $wsl + '$'))
        $l = Get-MenuLine "$base\v1kindfile.txt" "貼ったパスのファイル"
        Check "v22d 貼ったパスのファイルはfile" ($l -match ('^menu: "v1kindfile\.txt" kind=file items=Copy file \| Open with… \| Open folder \| Copy path' + $wsl + '$'))
        $l = Get-MenuLine "a powershell" "アプリ"
        Check "v22e アプリはapp, 項目は今と同じ" ($l -match '^menu: "[^"]*PowerShell[^"]*" kind=app items=Open new window( \| Open file location \| Copy path)? \| Run as administrator$')
        $l = Get-MenuLine "= 1+2" "計算の結果"
        Check "v22f 計算の結果はtext, 項目はCopy" ($l -match '^menu: "[^"]*" kind=text items=Copy$')
        # 探すフォルダーの行(%APPDATA%)にも, フォルダーのメニューを出す(X17. 11章の2でそろえた)
        $l = Get-MenuLine "appdata" "探すフォルダー"
        Check "v22g %APPDATA%の行はフォルダーのメニュー" ($l -match ('^menu: "%APPDATA%" kind=folder items=Copy file \| Copy path' + $wsl + '$'))
        Restore-Config $orig
        Start-Sleep -Milliseconds 1000
        Check "v22 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # ---- v1の11章の2(種類ごとの操作. X18〜X23)で使う道具 ----
    $v1base = "C:\e2e-roots\v1kind"
    $v1dir = Join-Path $v1base "v1kinddir"
    $v1scripts = Join-Path $cfgDir "scripts"
    # 探すフォルダーに$v1baseを足し, 検索のログを書く設定にする. 書く前の中身を返す
    function Set-V1Config([string]$Extra = "") {
        New-Item -ItemType Directory -Force -Path $v1dir | Out-Null
        "v1" | Set-Content (Join-Path $v1base "v1kindfile.txt")
        $cfg = Join-Path $cfgDir "config.toml"
        $orig = if (Test-Path $cfg) { Get-Content $cfg -Raw } else { "" }
        $n = (Get-Log).Length
        $line = "roots = ['%USERPROFILE%', '$v1base']"
        $text = if ($orig -match '(?m)^\s*roots\s*=') { [regex]::Replace($orig, '(?m)^\s*roots\s*=.*$', $line.Replace('$', '$$')) } else { $orig.TrimEnd() + "`n[files]`n$line`n" }
        $text = $text.TrimEnd() + "`n" + $Extra.TrimEnd() + "`n"
        # 同じ表を2つ書くと設定を読めない(ケース6, 23)ので, [debug]があればその中に書く
        # 前のケースが戻せずに search_log が残っていると, 同じ鍵が2つになって設定を読めない. 先に消す
        $text = [regex]::Replace($text, '(?m)^[ \t]*search_log[ \t]*=.*(\r?\n)?', '')
        $text = if ($text -match '(?m)^\[debug\][ \t\r]*$') { [regex]::Replace($text, '(?m)^\[debug\][ \t\r]*$', "[debug]`nsearch_log = true") } else { $text.TrimEnd() + "`n[debug]`nsearch_log = true`n" }
        $text | Set-Content -Encoding utf8NoBOM -NoNewline $cfg
        Wait-Until { (Get-LogSince $n) -match [regex]::Escape("user index: ${v1base}:") } 15000 | Out-Null
        # 索引を作り直すと, アプリの一覧も読み直す. アプリの一覧は作り直しの合図を2秒ごとに見るので, 索引より遅れて届き,
        # 届くと一覧を出し直して, 選んだ行や初めての確かめが戻る(v25, v28b, v35bで起きた). 設定は2回読み直されることがあり,
        # 前のケースが戻した分のapps:の行も後から届くので, 最後の設定の行と最後の索引の行より後にapps:の行が出るのを待つ
        Wait-Until {
            $l = Get-LogSince $n
            $ap = $l.LastIndexOf(" apps: ")
            ($ap -gt $l.LastIndexOf(" config: ")) -and ($ap -gt $l.LastIndexOf("user index: ${v1base}:"))
        } 4000 | Out-Null
        Wait-LogQuiet 800 500
        return $orig
    }
    # [extensions] の off を書く. 表がもうあれば(設定画面で保存すると書かれる)中の off を差し替える. 同じ表を2つ書くと設定を読めない
    function Set-V1ExtOff([string[]]$Names) {
        $cfg = Join-Path $cfgDir "config.toml"
        $text = if (Test-Path $cfg) { Get-Content $cfg -Raw } else { "" }
        $off = "off = [" + (($Names | ForEach-Object { '"' + $_ + '"' }) -join ", ") + "]"
        $m = [regex]::Match($text, '(?ms)^\[extensions\][ \t]*\r?\n(.*?)(?=^\[|\z)')
        if ($m.Success) {
            $body = [regex]::Replace($m.Groups[1].Value, '(?m)^[ \t]*off[ \t]*=[^\n]*(\n|\z)', '')
            $text = $text.Substring(0, $m.Index) + "[extensions]`n$off`n" + $body + $text.Substring($m.Index + $m.Length)
        } else { $text = $text.TrimEnd() + "`n[extensions]`n$off`n" }
        $text | Set-Content -Encoding utf8NoBOM -NoNewline $cfg
    }
    # 打って→を押し, menu:の行を返す(メニューは開いたまま). 出なければ空
    function Open-RowMenu([string]$Text) {
        if (-not (Open-Launcher)) { return "" }
        Clear-Input
        Type-Wait $Text 1500
        $m = (Get-Log).Length
        [E2E]::Press($VK.Right)
        Wait-Until { (Get-LogSince $m) -match "(?m)^\d+ menu: " } 3000 | Out-Null
        Start-Sleep -Milliseconds 300
        $got = ([regex]::Match((Get-LogSince $m), '(?m)(?<=^\d+ )menu: [^\r\n]*')).Value
        Write-Host "  $Text -> $got"
        return $got
    }
    # menu:の行の items= から題名の位置を数え, その数だけ↓を押す. 見つからなければ$false
    function Select-MenuItem([string]$Line, [string]$Title) {
        $items = ([regex]::Match($Line, 'items=(.*)$')).Groups[1].Value -split ' \| '
        $i = [array]::IndexOf($items, $Title)
        if ($i -lt 0) { return $false }
        for ($k = 0; $k -lt $i; $k++) { [E2E]::Press($VK.Down); Start-Sleep -Milliseconds 120 }
        Start-Sleep -Milliseconds 300
        return $true
    }
    function Close-Launcher { for ($i = 0; $i -lt 3 -and (Get-Launcher); $i++) { [E2E]::Press($VK.Esc); Wait-Until { -not (Get-Launcher) } 300 | Out-Null } }
    # 引数をファイルに書く操作のスクリプト. $Header は @hikidashi の行
    function Write-V1Script([string]$Name, [string[]]$Header, [string]$Out) {
        New-Item -ItemType Directory -Force -Path $v1scripts | Out-Null
        $body = ($Header | ForEach-Object { "# @hikidashi.$_" }) + @(
            'param([string]$Path, [string]$Note, [string]$To)',
            ('"$Path|$Note|$To|$($PSBoundParameters.Count)" | Set-Content -Encoding utf8 "' + $Out + '"'),
            '"done"')
        ($body -join "`r`n") | Set-Content -Encoding utf8 (Join-Path $v1scripts $Name)
    }

    # 11章の7(X33): キーワードのスクリプトにも初回の確認が付く. 前からのケースでは確かめ済みとして trusted.tsv に書く
    # 形はHikidashiと同じ: パス, タブ, 中身のFNV-1a 64の16進16桁(小文字)
    function Get-Fnv64([byte[]]$Bytes) {
        $h = [System.Numerics.BigInteger]::Parse("14695981039346656037")
        $p = [System.Numerics.BigInteger]::Parse("1099511628211")
        $m = [System.Numerics.BigInteger]::Pow(2, 64)
        foreach ($b in $Bytes) { $h = [System.Numerics.BigInteger]::Remainder([System.Numerics.BigInteger]::Multiply([System.Numerics.BigInteger]::op_ExclusiveOr($h, [System.Numerics.BigInteger]$b), $p), $m) }
        return $h.ToString("x").TrimStart('0').PadLeft(16, '0')
    }
    function Set-V1Trusted([string]$Path) {
        $tsv = Join-Path $cfgDir "trusted.tsv"
        # if の結果が1行だと文字列になり += が連結になるので, @() で配列にする
        $lines = @(if (Test-Path $tsv) { Get-Content $tsv | Where-Object { $_ -and -not $_.StartsWith("$Path`t") } })
        $lines += "$Path`t$(Get-Fnv64 ([IO.File]::ReadAllBytes($Path)))"
        ($lines -join "`n") + "`n" | Set-Content -Encoding utf8NoBOM -NoNewline $tsv
    }

    # X18, X15: フォルダーの操作のスクリプトが→のメニューのYour actionsに出る. 初めては確かめ, もう一度Enterで動く. 待たないものは終わりを知らせる
    Invoke-Case "v24 操作のスクリプト" {
        $out = Join-Path $v1base "act-out.txt"
        $outNone = Join-Path $v1base "none-out.txt"
        Remove-Item $out, $outNone -Force -ErrorAction SilentlyContinue
        Write-V1Script "e2e-act.ps1" @("title E2E act", "for folder") $out
        New-Item -ItemType Directory -Force -Path $v1scripts | Out-Null
        (@('# @hikidashi.title E2E none', '# @hikidashi.for folder', '# @hikidashi.wait none', 'param([string]$Path)', 'Start-Sleep -Seconds 2', ('"$Path" | Set-Content -Encoding utf8 "' + $outNone + '"'), ('"' + $outNone + '"')) -join "`r`n") | Set-Content -Encoding utf8 (Join-Path $v1scripts "e2e-none.ps1")
        $orig = Set-V1Config
        $l = Open-RowMenu "v1kinddir"
        Check "v24a フォルダーのメニューの終わりに操作が2つ" ($l -match '^menu: "v1kinddir" kind=folder items=Copy file \| Copy path( \| Copy WSL path)? \| E2E act \| E2E none$')
        Save-Screen "v24a Your actions" | Out-Null
        if (Select-MenuItem $l "E2E act") {
            $n = (Get-Log).Length
            [E2E]::Press($VK.Enter)
            Check "v24b 初めては確かめを出す" (Wait-Until { (Get-LogSince $n) -match 'action: confirm first run "E2E act"' } 3000)
            Start-Sleep -Milliseconds 600
            Save-Screen "v24b 初めての確かめ" | Out-Null
            Check "v24b まだ動かない" (-not (Test-Path $out))
            [E2E]::Press($VK.Enter)
            Check "v24c もう一度Enterで動く" (Wait-Until { (Get-LogSince $n) -match 'action: run "E2E act" wait=output args=0' } 3000)
            # 初めて動かすpowershell.exeは, Actionsのマシンで15秒近くかかることがある(v24cの一時的な失敗)
            Check "v24c 書かれたファイル" (Wait-Until { Test-Path $out } 30000)
            if (Test-Path $out) {
                $c = (Get-Content $out -Raw).Trim()
                Write-Host "  act-out: $c"
                Check "v24c 1つ目の引数はフォルダーのパス" ($c -like "$v1dir|*")
            }
            Start-Sleep -Milliseconds 800
            Save-Screen "v24c 出力" | Out-Null
        } else { Check "v24a E2E actを選べる" $false }
        Close-Launcher
        # 待たない: 確かめのあとStartedを出して閉じ, 終わったら知らせる
        $l = Open-RowMenu "v1kinddir"
        if (Select-MenuItem $l "E2E none") {
            $n = (Get-Log).Length
            [E2E]::Press($VK.Enter)
            Wait-Until { (Get-LogSince $n) -match 'action: confirm first run "E2E none"' } 3000 | Out-Null
            [E2E]::Press($VK.Enter)
            Check "v24d 待たないで動く" (Wait-Until { (Get-LogSince $n) -match 'action: run "E2E none" wait=none args=0' } 3000)
            Start-Sleep -Milliseconds 200
            Save-Screen "v24d Started" | Out-Null
            Check "v24d 窓を隠す" (Wait-Until { -not (Get-Launcher) } 3000)
            Check "v24e 終わり" (Wait-Until { (Get-LogSince $n) -match 'action: finished "E2E none" exit=0 after=\d+ms' } 15000)
            Check "v24e 知らせる" (Wait-Until { (Get-LogSince $n) -match 'notify: E2E none · Finished in \d+s' } 3000)
            Start-Sleep -Milliseconds 500
            Save-Screen "v24e 通知" | Out-Null
        } else { Check "v24d E2E noneを選べる" $false }
        Close-Launcher
        Remove-Item (Join-Path $v1scripts "e2e-act.ps1"), (Join-Path $v1scripts "e2e-none.ps1") -Force -ErrorAction SilentlyContinue
        Restore-Config $orig
        Start-Sleep -Milliseconds 1000
        Check "v24 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # X22: 動かすときの入力. 上の入力欄で1つずつ聞き, 省ける入力は空で渡さない. 前の値はTabで使う
    Invoke-Case "v25 動かすときの入力" {
        $out = Join-Path $v1base "args-out.txt"
        Remove-Item $out -Force -ErrorAction SilentlyContinue
        Write-V1Script "e2e-args.ps1" @("title E2E args", "for folder", "argument note", "argument to?") $out
        $orig = Set-V1Config
        $l = Open-RowMenu "v1kinddir"
        if (Select-MenuItem $l "E2E args") {
            $n = (Get-Log).Length
            [E2E]::Press($VK.Enter)
            Wait-Until { (Get-LogSince $n) -match 'action: confirm first run "E2E args"' } 3000 | Out-Null
            [E2E]::Press($VK.Enter)
            Check "v25a 1つ目を聞く" (Wait-Until { (Get-LogSince $n) -match 'action: ask "E2E args" 1/2' } 3000)
            Save-Screen "v25a note" | Out-Null
            Type-Wait "abc" 300
            [E2E]::Press($VK.Enter)
            Check "v25b 2つ目を聞く" (Wait-Until { (Get-LogSince $n) -match 'action: ask "E2E args" 2/2' } 3000)
            Save-Screen "v25b to" | Out-Null
            [E2E]::Press($VK.Enter)
            Check "v25c 動く" (Wait-Until { (Get-LogSince $n) -match 'action: run "E2E args" wait=output args=1' } 3000)
            Check "v25c 書かれたファイル" (Wait-Until { Test-Path $out } 30000)
            if (Test-Path $out) {
                $c = (Get-Content $out -Raw).Trim()
                Write-Host "  args-out: $c"
                Check "v25c 引数はパスとabcの2つ" ($c -eq "$v1dir|abc||2")
            }
        } else { Check "v25a E2E argsを選べる" $false }
        Close-Launcher
        # 2回目: 確かめはなく, 前の値をTabで使う
        Remove-Item $out -Force -ErrorAction SilentlyContinue
        $l = Open-RowMenu "v1kinddir"
        if (Select-MenuItem $l "E2E args") {
            $n = (Get-Log).Length
            [E2E]::Press($VK.Enter)
            Check "v25d 2回目は確かめない" (Wait-Until { (Get-LogSince $n) -match 'action: ask "E2E args" 1/2' } 3000)
            Check "v25d 確かめのログがない" (-not ((Get-LogSince $n) -match 'action: confirm first run "E2E args"'))
            Start-Sleep -Milliseconds 300
            Save-Screen "v25d 前の値" | Out-Null
            [E2E]::Press($VK.Tab)
            Start-Sleep -Milliseconds 300
            [E2E]::Press($VK.Enter)
            Wait-Until { (Get-LogSince $n) -match 'action: ask "E2E args" 2/2' } 3000 | Out-Null
            [E2E]::Press($VK.Enter)
            Check "v25e Tabで入れた値で動く" (Wait-Until { (Test-Path $out) -and ((Get-Content $out -Raw).Trim() -eq "$v1dir|abc||2") } 10000)
        } else { Check "v25d E2E argsを選べる" $false }
        Close-Launcher
        Remove-Item (Join-Path $v1scripts "e2e-args.ps1") -Force -ErrorAction SilentlyContinue
        Restore-Config $orig
        Start-Sleep -Milliseconds 1000
        Check "v25 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # X21: Enterで別のソフトで開く([open.ext]), URLの操作([[kind.text.actions]]), 設定画面のActionsとApps(画像で見る)
    Invoke-Case "v26 Enterで開くソフトとURLの操作" {
        Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force
        $extra = "[[open_with]]`nname = `"Notepad`"`nexe = `"notepad.exe`"`nargs = `"`"`n[[kind.text.actions]]`ntitle = `"E2E search`"`nurl = `"https://example.com/?q={text}`"`n"
        $orig = Set-V1Config $extra
        # [open.ext]がひな形にあればその中に書く(同じ表を2つ書かない)
        $cfg = Join-Path $cfgDir "config.toml"
        $n = (Get-Log).Length
        $t = Get-Content $cfg -Raw
        $t = if ($t -match '(?m)^\[open\.ext\][ \t\r]*$') { [regex]::Replace($t, '(?m)^\[open\.ext\][ \t\r]*$', "[open.ext]`ntxt = `"Notepad`"") } else { $t.TrimEnd() + "`n[open.ext]`ntxt = `"Notepad`"`n" }
        $t | Set-Content -Encoding utf8NoBOM -NoNewline $cfg
        Wait-Until { (Get-LogSince $n) -match "config" } 6000 | Out-Null
        Start-Sleep -Milliseconds 800
        Check "v26 設定を読める" (-not ((Get-LogSince $n) -match "config error"))
        if (Open-Launcher) {
            Clear-Input
            Type-Wait "v1kindfile" 1500
            Save-Screen "v26a Enter Open in Notepad" | Out-Null
            $n = (Get-Log).Length
            [E2E]::Press($VK.Enter)
            Check "v26a Notepadで開く(ログ)" (Wait-Until { (Get-LogSince $n) -match 'open: with "Notepad"' } 3000)
            Check "v26a メモ帳が動く" (Wait-Until { @(Get-Process notepad -ErrorAction SilentlyContinue).Count -ge 1 } 8000)
            # X42(T2): 開く処理は裏のスレッドで行い, 開き終わってから窓が隠れる. 消えるまで待つ
            Check "v26a 開いたら窓が隠れる" (Wait-Until { -not (Get-Launcher) } 5000)
        } else { Check "v26a 窓が開く" $false }
        Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force
        Close-Launcher
        $l = Open-RowMenu "= 1+2"
        Check "v26b 計算の結果のメニューの終わりにURLの操作" ($l -match '^menu: "[^"]*" kind=text items=Copy \| E2E search$')
        Close-Launcher
        # 設定画面のAppsとActions(画像)
        if (Open-Launcher) {
            Clear-Input
            Type-Wait "hikidashi settings" 800
            [E2E]::Press($VK.Enter)
            if (Wait-Until { [bool](Get-AppWindows | Where-Object { $_.Width -ge 500 -and $_.Height -ge 400 }) } 6000) {
                $w = Get-AppWindows | Where-Object { $_.Width -ge 500 -and $_.Height -ge 400 } | Select-Object -First 1
                [E2E]::Click($w.X + 60, $w.Y + 70, $false)
                Start-Sleep -Milliseconds 300
                foreach ($i in 1..4) { [E2E]::Press($VK.Down); Start-Sleep -Milliseconds 150 }
                Start-Sleep -Milliseconds 800
                Save-Screen "v26c 設定 Apps" | Out-Null
                [E2E]::Press($VK.Down)
                Start-Sleep -Milliseconds 800
                Save-Screen "v26c 設定 Actions" | Out-Null
                [E2E]::Press($VK.F4, $VK.Alt)
                Start-Sleep -Milliseconds 500
            } else { Check "v26c 設定画面が出る" $false }
        }
        Restore-Config $orig
        Start-Sleep -Milliseconds 1000
        Check "v26 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # X20: AIの答え(@hikidashiの行のあるスクリプト)をコピーすると気づき, 次に出したとき一番上の行をEnterで保存する
    Invoke-Case "v27 AIの答えを保存" {
        $saved = Join-Path $v1scripts "e2e-ai.ps1"
        Remove-Item $saved -Force -ErrorAction SilentlyContinue
        $orig = Set-V1Config
        $cfg = Join-Path $cfgDir "config.toml"
        $n = (Get-Log).Length
        ((Get-Content $cfg -Raw) -replace '(?m)^\[debug\][ \t\r]*$', "[debug]`nai_watch = true") | Set-Content -Encoding utf8NoBOM -NoNewline $cfg
        Wait-Until { (Get-LogSince $n) -match "config" } 6000 | Out-Null
        Start-Sleep -Milliseconds 800
        $n = (Get-Log).Length
        $script = "Here is the script.`n``````powershell`n# @hikidashi.title E2E AI`n# @hikidashi.for folder`n# @hikidashi.file e2e-ai.ps1`nparam([string]`$Path)`n`"ai `$Path`"`n```````n"
        Set-Clipboard -Value $script
        Check "v27a コピーに気づく" (Wait-Until { (Get-LogSince $n) -match 'ai: script detected "E2E AI" for=folder' } 5000)
        Start-Sleep -Milliseconds 800
        Save-Screen "v27a 通知" | Out-Null
        if (Open-Launcher) {
            Start-Sleep -Milliseconds 800
            Save-Screen "v27b Save as an action" | Out-Null
            [E2E]::Press($VK.Enter)
            Check "v27b 保存した(ログ)" (Wait-Until { (Get-LogSince $n) -match 'ai: saved e2e-ai\.ps1' } 3000)
            Check "v27b ファイルができた" (Test-Path $saved)
            if (Test-Path $saved) { Check "v27b コードブロックの印を除いた" (-not ((Get-Content $saved -Raw) -match '```')) }
        } else { Check "v27b 窓が開く" $false }
        Close-Launcher
        Start-Sleep -Milliseconds 800
        $l = Open-RowMenu "v1kinddir"
        Check "v27c フォルダーのメニューに出る" ($l -match '\| E2E AI$')
        Close-Launcher
        Remove-Item $saved -Force -ErrorAction SilentlyContinue
        Restore-Config $orig
        Start-Sleep -Milliseconds 1000
        Check "v27 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # X25: 一致がないときは差し込み(ChatGPT, Google, 自分で足したURL)を全部行で並べる. 一致があるときは出さず, キーだけで使う
    Invoke-Case "v28 一致がないときの差し込み" {
        $fb = "[[fallback]]`nbuiltin = `"chatgpt`"`n[[fallback]]`nbuiltin = `"google`"`n[[fallback]]`nname = `"E2E wiki`"`nurl = `"https://example.com/?q={q}`"`nkey = `"Ctrl+Alt+Shift+Enter`"`n"
        $orig = Set-V1Config $fb
        $n = (Get-Log).Length
        Check "v28 設定を読める" (-not ((Get-LogSince $n) -match "config error"))
        $none = "qzxwvk"
        if (Open-Launcher) {
            Clear-Input
            $n = (Get-Log).Length
            Type-Wait $none 1500
            $l = Get-LogSince $n
            $last = (($l -split "`n") | Where-Object { $_ -match "search: " } | Select-Object -Last 1)
            Write-Host "  $last"
            Check "v28a 一致がないと差し込みが3行" ($last -match "search: `"$none`" mode all rows 3 [^\r\n]*top `"$none`"")
            Save-Screen "v28a 差し込みの3行" | Out-Null
            [E2E]::Press($VK.Down); Start-Sleep -Milliseconds 150
            [E2E]::Press($VK.Down); Start-Sleep -Milliseconds 400
            Save-Screen "v28b 3行目(Enter Search E2E wiki)" | Out-Null
            $n = (Get-Log).Length
            [E2E]::Press($VK.Enter)
            Check "v28b Enterで足したURLを開く" (Wait-Until { (Get-LogSince $n) -match 'fallback: open "E2E wiki"' } 3000)
            Start-Sleep -Milliseconds 1500
        } else { Check "v28a 窓が開く" $false }
        # 一致があるときは差し込みを出さない. キーでは開く
        if (Open-Launcher) {
            Clear-Input
            $n = (Get-Log).Length
            Type-Wait "v1kinddir" 1500
            $last = ((Get-LogSince $n) -split "`n") | Where-Object { $_ -match "search: " } | Select-Object -Last 1
            Write-Host "  $last"
            Check "v28c 一致があると1行目は一致したもの" ($last -match 'search: "v1kinddir" [^\r\n]*top "v1kinddir"')
            Save-Screen "v28c 一致があるとき(差し込みなし)" | Out-Null
            $n = (Get-Log).Length
            [E2E]::Press($VK.Enter, $VK.Ctrl, $VK.Alt, $VK.Shift)
            Check "v28c キーで足したURLを開く" (Wait-Until { (Get-LogSince $n) -match 'fallback: open "E2E wiki"' } 3000)
            Start-Sleep -Milliseconds 1500
        } else { Check "v28c 窓が開く" $false }
        # 設定画面のWeb(画像). 開いて閉じても[[fallback]]を書き直さない
        $cfg = Join-Path $cfgDir "config.toml"
        $before = Get-Content $cfg -Raw
        if (Open-Launcher) {
            Clear-Input
            Type-Wait "hikidashi settings" 800
            [E2E]::Press($VK.Enter)
            if (Wait-Until { [bool](Get-AppWindows | Where-Object { $_.Width -ge 500 -and $_.Height -ge 400 }) } 6000) {
                $w = Get-AppWindows | Where-Object { $_.Width -ge 500 -and $_.Height -ge 400 } | Select-Object -First 1
                [E2E]::Click($w.X + 60, $w.Y + 70, $false)
                Start-Sleep -Milliseconds 300
                foreach ($i in 1..6) { [E2E]::Press($VK.Down); Start-Sleep -Milliseconds 150 }
                Start-Sleep -Milliseconds 800
                Save-Screen "v28d 設定 Web(When nothing matches)" | Out-Null
                [E2E]::Press($VK.F4, $VK.Alt)
                Start-Sleep -Milliseconds 800
            } else { Check "v28d 設定画面が出る" $false }
        }
        Check "v28d 設定画面を開いて閉じても[[fallback]]は同じ" ((Get-Content $cfg -Raw) -eq $before)
        # Googleだけにすると, 一致がないとき1行で, 先読みしない
        $n = (Get-Log).Length
        $t = (Get-Content $cfg -Raw).Replace($fb.TrimEnd().Replace("`n", "`r`n"), "").Replace($fb.TrimEnd(), "")
        $t = $t.TrimEnd() + "`n[[fallback]]`nbuiltin = `"google`"`n"
        $t | Set-Content -Encoding utf8NoBOM -NoNewline $cfg
        Wait-Until { (Get-LogSince $n) -match "config" } 6000 | Out-Null
        Start-Sleep -Milliseconds 800
        Check "v28e Googleだけの設定を読める" (-not ((Get-LogSince $n) -match "config error"))
        if (Open-Launcher) {
            Clear-Input
            $n = (Get-Log).Length
            Type-Wait $none 1500
            $l = Get-LogSince $n
            $last = (($l -split "`n") | Where-Object { $_ -match "search: " } | Select-Object -Last 1)
            Write-Host "  $last"
            Check "v28e Googleだけなら1行" ($last -match "search: `"$none`" mode all rows 1 ")
            Check "v28e ChatGPTのブラウザーを起動しない" (-not ($l -match "chatgpt: (started|opened)"))
            Close-Launcher
        } else { Check "v28e 窓が開く" $false }
        # 引数を取るスクリプトの行が出ているときは差し込みを出さない(X27). スクリプトは窓を出すときに読み直す
        $kwOut = Join-Path $v1base "kw-out.txt"
        Write-V1Script "e2e-kw.ps1" @("title E2E kw", "keyword e2ekw", "argument note") $kwOut
        if (Open-Launcher) {
            Clear-Input
            $n = (Get-Log).Length
            [E2E]::Type("e2ekw $none")
            Start-Sleep -Milliseconds 1500
            $last = ((Get-LogSince $n) -split "`n") | Where-Object { $_ -match "search: " } | Select-Object -Last 1
            Write-Host "  $last"
            Check "v28f スクリプトの行だけで差し込みなし" ($last -match "search: `"e2ekw $none`" mode all rows 1 [^\r\n]*top `"$none`"")
            Save-Screen "v28f スクリプトの行(差し込みなし)" | Out-Null
            Close-Launcher
        } else { Check "v28f 窓が開く" $false }
        Remove-Item (Join-Path $v1scripts "e2e-kw.ps1") -Force -ErrorAction SilentlyContinue
        Restore-Config $orig
        # 開いたブラウザーを閉じる. 残すと次のケース8の先読みが新しいウィンドウを見つけられず, 10秒ほかの窓が前に出られない
        Get-Process msedge, chrome -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
        Start-Sleep -Milliseconds 1000
        Check "v28 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # ---- v1の11章の4(辞書のデータ, 辞書モード, 拡張の一覧, snap. X28)で使う道具 ----
    $dictDir = Join-Path $cfgDir "extensions\dict"
    $extDir = Join-Path $cfgDir "extensions"
    $v29fb = "[[fallback]]`nbuiltin = `"chatgpt`"`n[[fallback]]`nbuiltin = `"google`"`n[[fallback]]`nname = `"E2E wiki`"`nurl = `"https://example.com/?q={q}`"`n"
    # 辞書のデータ: タブ区切り(UTF-8, BOMあり. 見出しの行あり)と, Shift_JISのCSV(2行目はよみが空で読めない)
    function Write-V1Dict {
        New-Item -ItemType Directory -Force -Path $dictDir | Out-Null
        $tsv = "よみ`t表記`t説明`nQZLNA`t低雑音増幅器`tLow Noise Amplifier. 受信の最初の増幅器`nふがほげ`t北棟会議室`t三階の奥の会議室`n"
        [IO.File]::WriteAllText((Join-Path $dictDir "glossary.tsv"), $tsv, [Text.UTF8Encoding]::new($true))
        [Text.Encoding]::RegisterProvider([Text.CodePagesEncodingProvider]::Instance)
        $csv = "ぴよぴよ,検収係,`"納品物を確かめる係, 二階`"`r`n,表記だけ,よみがない`r`n"
        [IO.File]::WriteAllText((Join-Path $dictDir "glossary.csv"), $csv, [Text.Encoding]::GetEncoding(932))
    }
    function Remove-V1Dict { Remove-Item $dictDir -Recurse -Force -ErrorAction SilentlyContinue }
    function Get-LastSearch([int]$n) { ((Get-LogSince $n) -split "`n") | Where-Object { $_ -match "search: `"" } | Select-Object -Last 1 }
    # 入力を空にして(モードも抜けて)打ち, 最後のsearch:の行を返す
    function Search-Text([string]$Text, [int]$Wait = 1500) {
        Clear-Input; [E2E]::Press($VK.Back); Start-Sleep -Milliseconds 200
        $n = (Get-Log).Length
        [E2E]::Type($Text)
        Wait-Search $Text $n $Wait
        $last = Get-LastSearch $n
        Write-Host "  $Text -> $last"
        return $last
    }
    # キーを押して開いたメニューのmenu:の行を返す
    function Get-MenuAfter([int]$n) {
        Wait-Until { (Get-LogSince $n) -match "(?m)^\d+ menu: " } 3000 | Out-Null
        Start-Sleep -Milliseconds 300
        $m = ([regex]::Match((Get-LogSince $n), '(?m)(?<=^\d+ )menu: [^\r\n]*')).Value
        Write-Host "  $m"
        return $m
    }
    # 入力を空にして打ち, →で開いたメニューのmenu:の行を返す
    function Open-ListMenu([string]$Text) {
        if (-not (Open-Launcher)) { return "" }
        Search-Text $Text | Out-Null
        $n = (Get-Log).Length
        [E2E]::Press($VK.Right)
        return (Get-MenuAfter $n)
    }
    $lookupItems = 'items=Ask ChatGPT \| Search Google \| Search E2E wiki \| Copy word \| Copy reading \| Copy description$'

    # X28: 辞書のデータ(extensions\dict). ふつうの検索の広げ方に足す. 読めない行はファイル名と行番号をログに. 直したら次に出したときに読み直す
    Invoke-Case "v29 辞書のデータ" {
        Remove-V1Dict
        New-Item -ItemType Directory -Force -Path (Join-Path $v1base "北棟会議室") | Out-Null
        $orig = Set-V1Config ""
        Write-V1Dict
        $n = (Get-Log).Length
        if (Open-Launcher) {
            Check "v29a 辞書のデータを読む(3語, 2ファイル)" (Wait-Until { (Get-LogSince $n) -match "dict: 3 words from 2 files" } 6000)
            Check "v29a 読めない行はファイル名と行番号" ((Get-LogSince $n) -match "dict: glossary\.csv line 2: needs a reading and a word")
            $last = Search-Text "fugahoge"
            Check "v29b ふつうの検索で辞書のデータの語に広がる" ($last -match 'mode all [^\r\n]*top "北棟会議室"')
            Close-Launcher
        } else { Check "v29a 窓が開く" $false }
        Remove-Item (Join-Path $dictDir "glossary.csv") -Force -ErrorAction SilentlyContinue
        $n = (Get-Log).Length
        if (Open-Launcher) {
            Check "v29c ファイルを消したら次に出したときに読み直す" (Wait-Until { (Get-LogSince $n) -match "dict: 2 words from 1 files" } 6000)
            Close-Launcher
        } else { Check "v29c 窓が開く" $false }
        Remove-V1Dict
        Restore-Config $orig
        Start-Sleep -Milliseconds 1000
        Check "v29 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # X28: 辞書モード(dic). 全部の語, よみ・表記・説明で引く, Enterで調べる先の一覧, よみが英字なら前に付けて渡す
    Invoke-Case "v30 辞書モード" {
        Remove-V1Dict
        $orig = Set-V1Config $v29fb
        Write-V1Dict
        $n = (Get-Log).Length
        if (Open-Launcher) {
            Wait-Until { (Get-LogSince $n) -match "dict: 3 words from 2 files" } 6000 | Out-Null
            $last = Search-Text "dic "
            Check "v30a dicだけなら全部の語をファイルの名前の順に" ($last -match 'mode dict rows 3 [^\r\n]*top "検収係"')
            Save-Screen "v30a dic(全部の語. 下の帯に読めない行が赤い字)" | Out-Null
            $n = (Get-Log).Length
            Type-Wait "qzlna" 1200
            $last = Get-LastSearch $n
            Write-Host "  qzlna -> $last"
            Check "v30b よみで引ける" ($last -match 'mode dict rows 1 [^\r\n]*top "低雑音増幅器"')
            Save-Screen "v30b dic qzlna(表記と, よみ · 説明)" | Out-Null
            $n = (Get-Log).Length
            [E2E]::Press($VK.Enter)
            $menu = Get-MenuAfter $n
            Check "v30c Enterで調べる先の一覧" ($menu -match ('^menu: "低雑音増幅器" kind=\w+ ' + $lookupItems))
            Save-Screen "v30c 調べる先の一覧" | Out-Null
            if (Select-MenuItem $menu "Search E2E wiki") {
                $n = (Get-Log).Length
                [E2E]::Press($VK.Enter)
                Check "v30d よみが英字なら前に付けて渡す" (Wait-Until { (Get-LogSince $n) -match 'dict: look up "QZLNA 低雑音増幅器" with "E2E wiki"' } 3000)
                Start-Sleep -Milliseconds 1500
            } else { Check "v30d 一覧にSearch E2E wikiがある" $false }
        } else { Check "v30a 窓が開く" $false }
        if (Open-Launcher) {
            $last = Search-Text "dic jushin"
            Check "v30e 説明も探す(受信)" ($last -match 'mode dict rows \d+ [^\r\n]*top "低雑音増幅器"')
            $last = Search-Text "dic kenshu"
            Check "v30f 表記も探す(検収)" ($last -match 'mode dict rows \d+ [^\r\n]*top "検収係"')
            Close-Launcher
        } else { Check "v30e 窓が開く" $false }
        Remove-V1Dict
        Restore-Config $orig
        Get-Process msedge, chrome -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
        Start-Sleep -Milliseconds 1000
        Check "v30 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # X28: 拡張の一覧(items). 本体が探すための語でも絞る. →の一番下にRefresh list. ないファイルの行は操作を出さない(X11)
    Invoke-Case "v31 拡張の一覧" {
        $orig = Set-V1Config ""
        New-Item -ItemType Directory -Force -Path $extDir | Out-Null
        $js = @'
let n = 0;
export const meta = { title: "E2E list", keyword: "e2elist", refresh: 3600 };
export function items(ctx) {
  n++;
  // 2回目からは1.5秒かける(読み直す間の帯を撮るため)
  if (n > 1) { const t = Date.now(); while (Date.now() - t < 1500) {} }
  return [
    { id: "a", title: "E2E read " + n, subtitle: "count", kind: "text", value: "read " + n },
    { id: "b", title: "北棟の議事録", subtitle: "url row", words: ["minutes"], kind: "url", value: "https://example.com/minutes" },
    { id: "c", title: "Missing file", subtitle: "path that does not exist", kind: "file", value: "C:\\e2e-roots\\nope\\missing.txt" }
  ];
}
'@
        $js | Set-Content -Encoding utf8NoBOM (Join-Path $extDir "e2elist.js")
        $n = (Get-Log).Length
        if (Open-Launcher) {
            Clear-Input
            [E2E]::Type("e2elist ")
            Check "v31a 一覧を読む" (Wait-Until { (Get-LogSince $n) -match "ext: items e2elist 3 rows in \d+ ms" } 6000)
            Start-Sleep -Milliseconds 500
            Save-Screen "v31a 拡張の一覧" | Out-Null
            Search-Text "e2elist missing" | Out-Null
            Save-Screen "v31c ないファイルの行(2行目 Not found)" | Out-Null
            Close-Launcher
        } else { Check "v31a 窓が開く" $false }
        $l = Open-ListMenu "e2elist minutes"
        Check "v31b 探すための語で絞れ, →の一番下にRefresh list" ($l -match '^menu: "北棟の議事録" kind=url items=.* \| Refresh list$')
        Close-Launcher
        $l = Open-ListMenu "e2elist missing"
        Check "v31c ないファイルの行は操作を出さない(X11)" ($l -match '^menu: "Missing file" kind=file items=Refresh list$')
        Close-Launcher
        $l = Open-ListMenu "e2elist read"
        Check "v31d 1回目の一覧" ($l -match '^menu: "E2E read 1"')
        if (Select-MenuItem $l "Refresh list") {
            $n = (Get-Log).Length
            [E2E]::Press($VK.Enter)
            Check "v31d Refresh listで読み直す" (Wait-Until { (Get-LogSince $n) -match 'list: refresh "e2elist" \(menu\)' } 3000)
            Start-Sleep -Milliseconds 400
            Save-Screen "v31d 読み直す間(前の一覧のまま, 下の帯にUpdating E2E list…)" | Out-Null
            Check "v31d 読み直した" (Wait-Until { (Get-LogSince $n) -match "ext: items e2elist 3 rows" } 6000)
            Close-Launcher
            $l = Open-ListMenu "e2elist read"
            Check "v31e 読み直した一覧" ($l -match '^menu: "E2E read 2"')
            Close-Launcher
        } else { Check "v31d メニューにRefresh listがある" $false }
        Remove-Item (Join-Path $extDir "e2elist.js") -Force -ErrorAction SilentlyContinue
        Restore-Config $orig
        Start-Sleep -Milliseconds 1000
        Check "v31 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # X28: 計算のほかの行もCtrl+Sで保存する. snapで開くと元の行と同じ動き(種類と値を残す)
    Invoke-Case "v32 snapで行を保存" {
        Remove-V1Dict
        $orig = Set-V1Config $v29fb
        Write-V1Dict
        $n = (Get-Log).Length
        if (Open-Launcher) {
            Wait-Until { (Get-LogSince $n) -match "dict: 3 words from 2 files" } 6000 | Out-Null
            $last = Search-Text "v1kinddir"
            $n = (Get-Log).Length
            [E2E]::Press($VK.S, $VK.Ctrl)
            Check "v32a ふつうの検索の行を保存" (Wait-Until { (Get-LogSince $n) -match 'snapshot: saved "v1kinddir" \(\d+ rows\)' } 3000)
            Start-Sleep -Milliseconds 300
            Save-Screen "v32a 保存した(下の帯)" | Out-Null
            $last = Search-Text "dic qzlna"
            $n = (Get-Log).Length
            [E2E]::Press($VK.S, $VK.Ctrl)
            Check "v32b 辞書モードの行を保存" (Wait-Until { (Get-LogSince $n) -match 'snapshot: saved "(dic )?qzlna" \(1 rows\)' } 3000)
            $last = Search-Text "snap "
            Check "v32c snapの1行目は辞書の行" ($last -match 'mode snap rows \d+ [^\r\n]*top "(dic )?qzlna \u2192 低雑音増幅器"')
            Save-Screen "v32c snapの一覧" | Out-Null
            [E2E]::Press($VK.Enter)
            Start-Sleep -Milliseconds 800
            $n = (Get-Log).Length
            [E2E]::Press($VK.Enter)
            $menu = Get-MenuAfter $n
            Check "v32d 保存した辞書の行もEnterで調べる先の一覧" ($menu -match ('^menu: "低雑音増幅器" kind=\w+ ' + $lookupItems))
            Close-Launcher
        } else { Check "v32a 窓が開く" $false }
        if (Open-Launcher) {
            $last = Search-Text "snap v1kinddir"
            Check "v32e snapで探せる" ($last -match 'mode snap rows \d+ [^\r\n]*top "v1kinddir \u2192 v1kinddir"')
            [E2E]::Press($VK.Enter)
            Start-Sleep -Milliseconds 800
            Save-Screen "v32e 保存したふつうの検索の行" | Out-Null
            $n = (Get-Log).Length
            [E2E]::Press($VK.Right)
            $menu = Get-MenuAfter $n
            Check "v32f 保存したフォルダーの行は元のフォルダーのメニュー" ($menu -match '^menu: "v1kinddir" kind=folder items=Copy file \| Copy path')
            Close-Launcher
        } else { Check "v32e 窓が開く" $false }
        Remove-V1Dict
        Restore-Config $orig
        Start-Sleep -Milliseconds 1000
        Check "v32 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # ---- v1の11章の5(スクリプトの入力の候補. X29)で使う道具 ----
    # 引数を | でつないでファイルに書くキーワードのスクリプト. $Header は @hikidashi の行
    function Write-V1KwScript([string]$Name, [string[]]$Header, [string]$Out) {
        New-Item -ItemType Directory -Force -Path $v1scripts | Out-Null
        $body = ($Header | ForEach-Object { "# @hikidashi.$_" }) + @(
            ('($args -join "|") | Set-Content -Encoding utf8 "' + $Out + '"'),
            '"done"')
        ($body -join "`r`n") | Set-Content -Encoding utf8 (Join-Path $v1scripts $Name)
        Set-V1Trusted (Join-Path $v1scripts $Name)
    }
    # 入力を空にして(モードも抜けて)打つ. 打つ前のログの位置を返す
    function Enter-Fresh([string]$Text) {
        Clear-Input; [E2E]::Press($VK.Back); Start-Sleep -Milliseconds 200
        $n = (Get-Log).Length
        [E2E]::Type($Text)
        Wait-Search $Text $n 600
        return $n
    }
    # スクリプトが書いたファイルの中身が$Expectになるまで待つ
    function Wait-Out([string]$Out, [string]$Expect, [int]$Ms = 10000) {
        $ok = Wait-Until { (Test-Path $Out) -and ((Get-Content $Out -Raw).Trim() -eq $Expect) } $Ms
        if (Test-Path $Out) { Write-Host "  out: $((Get-Content $Out -Raw).Trim())" } else { Write-Host "  out: (none)" }
        return $ok
    }

    # X29: キーワードのスクリプトを続けて打つ. 種類でない入力の書いた値の候補は薄く出しTabかEnterで入れる. 前の値, 候補にない字, "で囲んだ値. 操作の入力(1つずつ聞く形)でも同じ
    Invoke-Case "v33 文字の入力の候補(書いた値)" {
        $out = Join-Path $v1base "kw-out.txt"
        Remove-Item $out -Force -ErrorAction SilentlyContinue
        Write-V1KwScript "e2e-kwargs.ps1" @("title E2E args", "keyword e2ea", "argument size choices=alpha-one,beta-two,gamma", "argument note") $out
        $orig = Set-V1Config
        if (Open-Launcher) {
            $n = Enter-Fresh "e2ea "
            Check "v33a 1つ目の入力と候補の数" (Wait-Until { (Get-LogSince $n) -match 'args: "E2E args" size 1/2 type=choices candidates=3' } 3000)
            Type-Wait "be" 400
            Save-Screen "v33a 薄い続き(beta-two)" | Out-Null
            [E2E]::Press($VK.Enter)
            Check "v33b Enterで2つ目の入力へ" (Wait-Until { (Get-LogSince $n) -match 'args: "E2E args" note 2/2 type=text' } 3000)
            Check "v33b まだ動かない" (-not (Test-Path $out))
            Start-Sleep -Milliseconds 300
            Save-Screen "v33b 2つ目の入力と動かすものの行" | Out-Null
            Type-Wait "hello world" 300
            [E2E]::Press($VK.Enter)
            Check "v33c 候補と空白のある最後の入力が渡る" (Wait-Out $out "beta-two|hello world")
            Close-Launcher
        } else { Check "v33a 窓が開く" $false }
        # 2回目: 空のときは前の値が薄く出て, Tabで入る
        Remove-Item $out -Force -ErrorAction SilentlyContinue
        if (Open-Launcher) {
            $n = Enter-Fresh "e2ea "
            Wait-Until { (Get-LogSince $n) -match 'args: "E2E args" size 1/2' } 3000 | Out-Null
            Save-Screen "v33d 空のときは前の値" | Out-Null
            [E2E]::Press($VK.Tab)
            Start-Sleep -Milliseconds 300
            [E2E]::Press($VK.Enter)
            Wait-Until { (Get-LogSince $n) -match 'args: "E2E args" note 2/2' } 3000 | Out-Null
            Type-Wait "x" 300
            [E2E]::Press($VK.Enter)
            Check "v33d Tabで前の値が入る" (Wait-Out $out "beta-two|x")
            Close-Launcher
        } else { Check "v33d 窓が開く" $false }
        # 候補にない字と, "で囲んだ空白のある値
        Remove-Item $out -Force -ErrorAction SilentlyContinue
        if (Open-Launcher) {
            Enter-Fresh "e2ea zeta y" | Out-Null
            [E2E]::Press($VK.Enter)
            Check "v33e 候補にない字もそのまま渡る" (Wait-Out $out "zeta|y")
            Close-Launcher
        } else { Check "v33e 窓が開く" $false }
        Remove-Item $out -Force -ErrorAction SilentlyContinue
        if (Open-Launcher) {
            Enter-Fresh 'e2ea "two words" z' | Out-Null
            [E2E]::Press($VK.Enter)
            Check "v33f 囲んだ値は1つ" (Wait-Out $out "two words|z")
            Close-Launcher
        } else { Check "v33f 窓が開く" $false }
        # 種類ごとの操作の入力(X22. 1つずつ聞く形)でも, 書いた値の候補を薄く出す
        $outTo = Join-Path $v1base "to-out.txt"
        Remove-Item $outTo -Force -ErrorAction SilentlyContinue
        Write-V1Script "e2e-to.ps1" @("title E2E to", "for folder", "argument note", 'argument to? choices="Sales Dept,Design Dept,QA Dept"') $outTo
        $l = Open-RowMenu "v1kinddir"
        if (Select-MenuItem $l "E2E to") {
            $n = (Get-Log).Length
            [E2E]::Press($VK.Enter)
            Wait-Until { (Get-LogSince $n) -match 'action: confirm first run "E2E to"' } 3000 | Out-Null
            [E2E]::Press($VK.Enter)
            Wait-Until { (Get-LogSince $n) -match 'action: ask "E2E to" 1/2' } 3000 | Out-Null
            Type-Wait "memo" 300
            [E2E]::Press($VK.Enter)
            Check "v33g 1つずつ聞く形でも書いた値の候補" (Wait-Until { (Get-LogSince $n) -match 'args: "E2E to" to 2/2 type=choices candidates=3' } 3000)
            Type-Wait "des" 400
            Save-Screen "v33g 薄い続き(Design Dept)" | Out-Null
            [E2E]::Press($VK.Enter)
            Check "v33h Enterで候補が渡る" (Wait-Out $outTo "$v1dir|memo|Design Dept|3")
        } else { Check "v33g E2E toを選べる" $false }
        Close-Launcher
        Remove-Item (Join-Path $v1scripts "e2e-kwargs.ps1"), (Join-Path $v1scripts "e2e-to.ps1") -Force -ErrorAction SilentlyContinue
        Restore-Config $orig
        Start-Sleep -Milliseconds 1000
        Check "v33 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # X29: 入力の名前が引き出しの種類なら, その種類の行だけを検索して下に並べる. in=と拡張子で限る. ( )の中は検索の式. 入力欄は書き換えず1行目が値. 1つずつ聞く形では( )なしで絞れる
    Invoke-Case "v34 種類の入力で引き出しの検索" {
        $root = Join-Path $v1base "v34root"
        foreach ($d in @("kakeibo", "kakeibo-app", "notes\deep")) { New-Item -ItemType Directory -Force -Path (Join-Path $root $d) | Out-Null }
        foreach ($f in @("a_2025-11.csv", "a_2025-12.csv", "a_2025-12.txt")) { "x" | Set-Content (Join-Path $root $f) }
        New-Item -ItemType Directory -Force -Path (Join-Path $v1base "v34out\kakeibo-out") | Out-Null
        $out = Join-Path $v1base "dir-out.txt"
        $outF = Join-Path $v1base "file-out.txt"
        Remove-Item $out, $outF -Force -ErrorAction SilentlyContinue
        Write-V1KwScript "e2e-dir.ps1" @("title E2E dir", "keyword e2ed", "argument folder in=$root", "argument tag choices=t1,t2") $out
        Write-V1KwScript "e2e-file.ps1" @("title E2E file", "keyword e2ef", "argument file in=$root .csv") $outF
        $orig = Set-V1Config
        $app = Join-Path $root "kakeibo-app"
        if (Open-Launcher) {
            $n = Enter-Fresh "e2ed kakeibo-a"
            Check "v34a 種類の入力" (Wait-Until { (Get-LogSince $n) -match 'args: "E2E dir" folder 1/2 type=folder' } 3000)
            Check "v34a 検索の行で探す" (Wait-Until { (Get-LogSince $n) -match 'args: rows "kakeibo-a" 1 top "kakeibo-app"' } 3000)
            Save-Screen "v34a フォルダーの行" | Out-Null
            [E2E]::Type(" t2")
            Check "v34b 空白で次の入力へ" (Wait-Until { (Get-LogSince $n) -match 'args: "E2E dir" tag 2/2 type=choices candidates=2' } 3000)
            Start-Sleep -Milliseconds 300
            Save-Screen "v34b 入力欄は書き換えず下の行に値" | Out-Null
            [E2E]::Press($VK.Enter)
            Check "v34b 1行目のフルパスが渡る" (Wait-Out $out "$app|t2")
            Close-Launcher
        } else { Check "v34a 窓が開く" $false }
        Remove-Item $out -Force -ErrorAction SilentlyContinue
        if (Open-Launcher) {
            $n = Enter-Fresh "e2ed kakeibo-o"
            Check "v34c 書いた場所の外は出ない" (Wait-Until { (Get-LogSince $n) -match 'args: rows "kakeibo-o" 0 top ""' } 3000)
            $n = Enter-Fresh "e2ed (notes dee)"
            Check "v34d 親のパスの語に一致" (Wait-Until { (Get-LogSince $n) -match 'args: rows "notes dee" 1 top "deep"' } 3000)
            $n = Enter-Fresh "e2ed (kakeibo app)"
            Check "v34e ( )の中は2語の絞り込み" (Wait-Until { (Get-LogSince $n) -match 'args: rows "kakeibo app" 1 top "kakeibo-app"' } 3000)
            Save-Screen "v34e ( )で絞る" | Out-Null
            Type-Wait " t1" 400
            [E2E]::Press($VK.Enter)
            Check "v34e 絞った行が渡る" (Wait-Out $out "$app|t1")
            Close-Launcher
        } else { Check "v34c 窓が開く" $false }
        Remove-Item $out -Force -ErrorAction SilentlyContinue
        if (Open-Launcher) {
            $n = Enter-Fresh "e2ef (a_*-12.csv)"
            Check "v34f ファイルは場所と拡張子で限り, *で形を指定" (Wait-Until { (Get-LogSince $n) -match 'args: rows "a_\*-12\.csv" 1 top "a_2025-12\.csv"' } 3000)
            Save-Screen "v34f ファイルの行" | Out-Null
            [E2E]::Press($VK.Enter)
            Check "v34f ファイルのパスが渡る" (Wait-Out $outF (Join-Path $root "a_2025-12.csv"))
            Close-Launcher
        } else { Check "v34f 窓が開く" $false }
        if (Open-Launcher) {
            $n = Enter-Fresh "e2ed zzz"
            Check "v34g 一致がない" (Wait-Until { (Get-LogSince $n) -match 'args: rows "zzz" 0 top ""' } 3000)
            Save-Screen "v34g Use zzz" | Out-Null
            Type-Wait " t1" 400
            [E2E]::Press($VK.Enter)
            Check "v34g 打った字がそのまま渡る" (Wait-Out $out "zzz|t1")
            Close-Launcher
        } else { Check "v34g 窓が開く" $false }
        Remove-Item $out -Force -ErrorAction SilentlyContinue
        if (Open-Launcher) {
            # 続けて打つ形で空白まで打つ(1つずつ聞く形とは別の経路)
            $n = Enter-Fresh "e2ed "
            Check "v34j 続けて打つ形でも前に使ったフォルダーが先" (Wait-Until { (Get-LogSince $n) -match 'args: rows "" \d+ top "kakeibo-app"' } 3000)
            Save-Screen "v34j 続けて打つ形(前に使ったものが先)" | Out-Null
            Close-Launcher
        } else { Check "v34j 窓が開く" $false }
        if (Open-Launcher) {
            $n = Enter-Fresh "e2ed"
            Start-Sleep -Milliseconds 400
            [E2E]::Press($VK.Enter)
            Check "v34h Enterで1つずつ聞く形" (Wait-Until { (Get-LogSince $n) -match 'action: ask "E2E dir" 1/2' } 3000)
            Save-Screen "v34h 1つずつ聞く(前に使ったものが先)" | Out-Null
            Check "v34h 空のときは前に使ったフォルダーが先" (Wait-Until { (Get-LogSince $n) -match 'args: rows "" \d+ top "kakeibo-app"' } 3000)
            [E2E]::Type("kakeibo app")
            Check "v34i ( )なしで2語で絞れる" (Wait-Until { (Get-LogSince $n) -match 'args: rows "kakeibo app" 1 top "kakeibo-app"' } 3000)
            [E2E]::Press($VK.Enter)
            Wait-Until { (Get-LogSince $n) -match 'action: ask "E2E dir" 2/2' } 3000 | Out-Null
            Type-Wait "t1" 300
            [E2E]::Press($VK.Enter)
            Check "v34i 1つずつ聞く形で動く" (Wait-Out $out "$app|t1")
            Close-Launcher
        } else { Check "v34h 窓が開く" $false }
        Remove-Item (Join-Path $v1scripts "e2e-dir.ps1"), (Join-Path $v1scripts "e2e-file.ps1") -Force -ErrorAction SilentlyContinue
        Restore-Config $orig
        Start-Sleep -Milliseconds 1000
        Check "v34 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # ---- v1の11章の6(拡張の部品. X30)で使う道具 ----
    # 小さなHTTPのサーバー(127.0.0.1:18765). 受けた要求を1行ずつ($netLog に "METHOD /path?query")書き, JSONか文を返す
    $netPort = 18765
    $netLog = Join-Path $env:TEMP "e2e-net.log"
    # -DelayMs: 要求を受けて記録したあと, 返すまで待つ時間(1つずつしか受けないので, 待つ間の次の要求は待たされる). 待つ間に相手が閉じたら, 返さずに次へ進み, ログに"CLOSED /path?query"を書く
    function Start-NetServer([int]$Port = $netPort, [int]$DelayMs = 0, [string]$LogPath = $netLog) {
        Remove-Item $LogPath -Force -ErrorAction SilentlyContinue
        New-Item -ItemType File -Force -Path $LogPath | Out-Null
        $job = Start-Job -ArgumentList $Port, $LogPath, $DelayMs -ScriptBlock {
            param($port, $logPath, $delay)
            $l = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Loopback, $port)
            $l.Start()
            while ($true) {
                # AcceptTcpClientで止まったままだとStop-Jobが約2分返らない(v36, v38, v40, v41で1件ごとに約2分). Start-Sleepで待てば止められる
                while (-not $l.Pending()) { Start-Sleep -Milliseconds 20 }
                $c = $l.AcceptTcpClient()
                try {
                    $s = $c.GetStream()
                    $r = [System.IO.StreamReader]::new($s, [System.Text.Encoding]::UTF8, $false, 4096, $true)
                    $first = $r.ReadLine()
                    if ([string]::IsNullOrEmpty($first)) { continue }
                    $len = 0
                    while ($true) { $h = $r.ReadLine(); if ([string]::IsNullOrEmpty($h)) { break }; if ($h -match '^(?i)content-length:\s*(\d+)') { $len = [int]$Matches[1] } }
                    if ($len -gt 0) { $buf = [char[]]::new($len); [void]$r.ReadBlock($buf, 0, $len) }
                    $parts = $first -split ' '
                    Add-Content -Path $logPath -Value ($parts[0] + " " + $parts[1])
                    $path = $parts[1]
                    if ($delay -gt 0) {
                        # 待つ間に相手が接続を閉じたら(打ち切り), 返さずに次の要求を受ける
                        $gone = $false
                        $sw = [Diagnostics.Stopwatch]::StartNew()
                        while ($sw.ElapsedMilliseconds -lt $delay) {
                            if ($c.Client.Poll(0, [System.Net.Sockets.SelectMode]::SelectRead) -and $c.Client.Available -eq 0) { $gone = $true; break }
                            Start-Sleep -Milliseconds 20
                        }
                        if ($gone) { Add-Content -Path $logPath -Value ("CLOSED " + $path); continue }
                    }
                    if ($path -like "/search*" -or $path -like "/slow*") {
                        $q = [uri]::UnescapeDataString(($path -replace '^.*[?&]q=([^&]*).*$', '$1'))
                        $body = '[{"id":"r1","title":"Result ' + $q + '"},{"id":"r2","title":"Second ' + $q + '"}]'
                    } else { $body = '{"ok":true}' }
                    $bytes = [System.Text.Encoding]::UTF8.GetBytes($body)
                    $head = [System.Text.Encoding]::ASCII.GetBytes("HTTP/1.1 200 OK`r`nContent-Type: application/json`r`nContent-Length: $($bytes.Length)`r`nConnection: close`r`n`r`n")
                    $s.Write($head, 0, $head.Length); $s.Write($bytes, 0, $bytes.Length); $s.Flush()
                } catch {} finally { $c.Close() }
            }
        }
        # 待ち受けが始まるまで待つ
        Wait-Until { try { $t = [System.Net.Sockets.TcpClient]::new("127.0.0.1", $Port); $t.Close(); $true } catch { $false } } 10000 | Out-Null
        Start-Sleep -Milliseconds 300
        Set-Content -Path $LogPath -Value $null
        return $job
    }
    function Stop-NetServer($job) { if ($job) { Stop-Job $job -ErrorAction SilentlyContinue; Remove-Job $job -Force -ErrorAction SilentlyContinue } }
    function Get-NetLog([string]$LogPath = $netLog) { if (Test-Path $LogPath) { @(Get-Content $LogPath | Where-Object { $_ }) } else { @() } }
    # 11章の7(X33): 送り先(meta.net)かクリップボードを書いた拡張は, 初めて使うときに許可を聞く. 前からのケースでは許可済みとして ext-allowed.json に書く
    $allowFile = Join-Path $cfgDir "ext-allowed.json"
    # X37: uses は許可のいるサービス(clipboard-history, calendar, contacts, processes, kill)だけ. run は "<名前>=<プログラム> <引数…>"(typing: true なら後ろに " [typing]")
    function Set-V1Allowed([string]$Name, [string[]]$Net, [bool]$Clipboard = $false, [string[]]$Uses = @(), [string[]]$Run = @()) {
        $all = if (Test-Path $allowFile) { try { Get-Content $allowFile -Raw | ConvertFrom-Json -AsHashtable } catch { @{} } } else { @{} }
        if (-not $all) { $all = @{} }
        # 空の配列を if の式で受けると $null になり, @($null) は [null] と書かれて本体が読めない. $null を除く
        $all[$Name] = [ordered]@{ net = @($Net | Where-Object { $_ }); clipboard = $Clipboard; uses = @($Uses | Where-Object { $_ }); run = @($Run | Where-Object { $_ }); date = (Get-Date -Format "yyyy-MM-dd") }
        $all | ConvertTo-Json -Depth 5 | Set-Content -Encoding utf8NoBOM $allowFile
    }
    function Write-V1Ext([string]$Name, [string]$Js, [switch]$NoAllow) {
        New-Item -ItemType Directory -Force -Path $extDir | Out-Null
        $Js | Set-Content -Encoding utf8NoBOM (Join-Path $extDir "$Name.js")
        if ($NoAllow) { return }
        $m = [regex]::Match($Js, 'net:\s*\[([^\]]*)\]')
        $net = if ($m.Success) { @([regex]::Matches($m.Groups[1].Value, '"([^"]+)"') | ForEach-Object { $_.Groups[1].Value }) } else { @() }
        $clip = $Js -match 'clipboard:\s*true'
        $u = [regex]::Match($Js, 'uses:\s*\[([^\]]*)\]')
        $uses = if ($u.Success) { @([regex]::Matches($u.Groups[1].Value, '"([^"]+)"') | ForEach-Object { $_.Groups[1].Value } | Where-Object { $_ -in @("clipboard-history", "calendar", "contacts", "processes", "kill") }) } else { @() }
        if ($net.Count -gt 0 -or $clip -or $uses.Count -gt 0) { Set-V1Allowed $Name $net $clip $uses }
    }
    # 打って→で開いたメニューで題の操作を選び, Enterを押す. 選べなければ$false
    function Invoke-RowAction([string]$Text, [string]$Title) {
        $l = Open-ListMenu $Text
        if (-not (Select-MenuItem $l $Title)) { Write-Host "  メニューに $Title がない: $l"; return $false }
        [E2E]::Press($VK.Enter)
        return $true
    }

    # X30: 拡張の行の操作. →のメニューに出て, 選ぶと関数が動く. 結果は下の帯(開いたまま)か, close: true なら閉じて通知. 投げたら赤い帯
    Invoke-Case "v35 拡張の行の操作" {
        # menu: の行は [debug] search_log のときだけ出る
        $orig = Set-V1Config ""
        Write-V1Ext "e2eact" @'
let n = 0;
export const meta = { title: "E2E act", keyword: "e2eact" };
export function items(ctx) {
  n++;
  return [{ id: "t1", title: "Task one " + n, subtitle: "task", kind: "text", value: "task one",
    actions: [{ title: "Complete task", run: "complete" }, { title: "Send memo", run: "send" }, { title: "Break", run: "boom" }, { title: "Ghost", run: "nothere" }] }];
}
export function complete(row, ctx) { return { message: "Completed: " + row.title, refresh: true }; }
export function send(row, ctx) { return { message: "Sent", close: true }; }
export function boom(row, ctx) { throw new Error("boom"); }
'@
        $l = Open-ListMenu "e2eact task"
        Check "v35a 操作が→のメニューに出る(関数のない操作は出ない)" (($l -match '^menu: "Task one 1"') -and ($l -match 'items=(.* \| )?Complete task \| Send memo \| Break( \||$)') -and ($l -notmatch 'Ghost'))
        if (Select-MenuItem $l "Complete task") {
            $n = (Get-Log).Length
            [E2E]::Press($VK.Enter)
            Check "v35b 操作が動いて, 開いたまま" (Wait-Until { (Get-LogSince $n) -match 'ext: action "e2eact" "Complete task" ok \d+ms close=false refresh=true' } 5000)
            Check "v35b 一覧を読み直す" (Wait-Until { (Get-LogSince $n) -match 'ext: items e2eact 1 rows' } 5000)
            Check "v35b ウィンドウは開いたまま" ([bool](Get-Launcher))
            Start-Sleep -Milliseconds 400
            Save-Screen "v35b 下の帯に Completed: Task one 1(緑)" | Out-Null
            Close-Launcher
            $l = Open-ListMenu "e2eact task"
            Check "v35b 読み直した一覧" ($l -match '^menu: "Task one 2"')
            Close-Launcher
        } else { Check "v35b メニューにComplete taskがある" $false; Close-Launcher }
        $n = (Get-Log).Length
        if (Invoke-RowAction "e2eact task" "Send memo") {
            Check "v35c close: true の操作" (Wait-Until { (Get-LogSince $n) -match 'ext: action "e2eact" "Send memo" ok \d+ms close=true refresh=false' } 5000)
            Check "v35c ウィンドウが閉じる" (Wait-Until { -not (Get-Launcher) } 3000)
            Start-Sleep -Milliseconds 800
            Save-Screen "v35c 通知の吹き出し(E2E act / Sent)" | Out-Null
        } else { Check "v35c メニューにSend memoがある" $false; Close-Launcher }
        $n = (Get-Log).Length
        if (Invoke-RowAction "e2eact task" "Break") {
            Check "v35d 投げた操作は失敗のログ" (Wait-Until { (Get-LogSince $n) -match 'ext: action "e2eact" "Break" failed: [^\r\n]*boom[^\r\n]* \d+ms' } 5000)
            Check "v35d ウィンドウは開いたまま" ([bool](Get-Launcher))
            Start-Sleep -Milliseconds 300
            Save-Screen "v35d 下の帯に赤い字 E2E act: boom" | Out-Null
        } else { Check "v35d メニューにBreakがある" $false }
        Close-Launcher
        Remove-Item (Join-Path $extDir "e2eact.js") -Force -ErrorAction SilentlyContinue
        Restore-Config $orig
        Start-Sleep -Milliseconds 1000
        Check "v35 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # X30, X12: 拡張の通信. 宣言した送り先だけ. 操作の中ではPOSTできる. 宣言の外は失敗
    Invoke-Case "v36 拡張の通信" {
        $orig = Set-V1Config ""
        $job = Start-NetServer
        Write-V1Ext "e2enet" @'
export const meta = { title: "E2E net", keyword: "e2enet", net: ["http://127.0.0.1:18765/"] };
export function items(ctx) {
  return [{ id: "m", title: "Memo target", kind: "text", value: "memo",
    actions: [{ title: "Send memo", run: "memo" }, { title: "Outside", run: "outside" }] }];
}
export function memo(row, ctx) {
  const r = ctx.http({ method: "POST", url: "http://127.0.0.1:18765/memo?token=e2e-hidden", headers: { "Content-Type": "text/plain" }, body: "hello" });
  return { message: "Status " + r.status };
}
export function outside(row, ctx) { ctx.http({ url: "http://127.0.0.1:18766/x" }); return "never"; }
'@
        $n = (Get-Log).Length
        if (Invoke-RowAction "e2enet memo" "Send memo") {
            Check "v36a 操作の中のPOST" (Wait-Until { (Get-LogSince $n) -match 'ext: http POST http://127\.0\.0\.1:18765/memo 200 \d+ms' } 8000)
            Check "v36a サーバーが受けた" (Wait-Until { (Get-NetLog) -contains "POST /memo?token=e2e-hidden" } 3000)
            Check "v36a 操作が済む" (Wait-Until { (Get-LogSince $n) -match 'ext: action "e2enet" "Send memo" ok \d+ms' } 5000)
            Check "v36a ログにURLの?より後ろを書かない" ((Get-LogSince $n) -notmatch 'e2e-hidden')
            Start-Sleep -Milliseconds 300
            Save-Screen "v36a 下の帯に Status 200" | Out-Null
        } else { Check "v36a メニューにSend memoがある" $false }
        Close-Launcher
        $n = (Get-Log).Length
        if (Invoke-RowAction "e2enet memo" "Outside") {
            Check "v36b 宣言の外は失敗" (Wait-Until { (Get-LogSince $n) -match 'ext: action "e2enet" "Outside" failed: [^\r\n]*not in meta\.net' } 5000)
        } else { Check "v36b メニューにOutsideがある" $false }
        Close-Launcher
        Remove-Item (Join-Path $extDir "e2enet.js") -Force -ErrorAction SilentlyContinue
        Restore-Config $orig
        Stop-NetServer $job
        Start-Sleep -Milliseconds 1000
        Check "v36 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # X30: 必要な設定(required)が空なら拡張を呼ばず, Set up の1行. Enterで設定画面
    $keyJs = @'
export const meta = { title: "E2E key", keyword: "e2ekey",
  settings: [{ key: "token", label: "Access token", secret: true, required: true }, { key: "space", label: "Space" }] };
export function search(q, ctx) { return [{ title: "Token ready", subtitle: "len " + ctx.settings.token.length, copy: "len " + ctx.settings.token.length }]; }
'@
    function Get-SettingsWindow { Get-AppWindows | Where-Object { $_.Width -ge 500 -and $_.Height -ge 400 } | Select-Object -First 1 }
    Invoke-Case "v37 必要な設定がないとき" {
        Remove-Item (Join-Path $cfgDir "secrets.dat") -Force -ErrorAction SilentlyContinue
        Write-V1Ext "e2ekey" $keyJs
        if (Open-Launcher) {
            Clear-Input
            $n = (Get-Log).Length
            [E2E]::Type("e2ekey ")
            Check "v37a Set up の行を出す" (Wait-Until { (Get-LogSince $n) -match 'ext: needs setting "e2ekey" "token"' } 5000)
            Start-Sleep -Milliseconds 400
            Save-Screen "v37a Set up E2E key / Access token is not set" | Out-Null
            [E2E]::Press($VK.Enter)
            $shown = Wait-Until { [bool](Get-SettingsWindow) } 6000
            Check "v37b Enterで設定画面が開く" $shown
            Start-Sleep -Milliseconds 800
            Save-Screen "v37b 設定画面" | Out-Null
            if ($shown) { [E2E]::Press($VK.F4, $VK.Alt); Wait-Until { -not (Get-SettingsWindow) } 3000 | Out-Null }
        } else { Check "v37a 窓が開く" $false }
        Close-Launcher
        Remove-Item (Join-Path $extDir "e2ekey.js") -Force -ErrorAction SilentlyContinue
        Start-Sleep -Milliseconds 1000
        Check "v37 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # X30: 詳しい内容は右の欄(ウィンドウが940に広がる). 通信する拡張のsearchは打つのが止まってから1回だけ呼ぶ
    Invoke-Case "v38 詳しい内容と打っている間の問い合わせ" {
        $job = Start-NetServer
        Write-V1Ext "e2edet" @'
export const meta = { title: "E2E detail", keyword: "e2edet", net: ["http://127.0.0.1:18765/"], wait_ms: 300 };
export function search(q, ctx) {
  const r = ctx.http({ url: "http://127.0.0.1:18765/search?q=" + encodeURIComponent(q) });
  // idに検索語を入れる(空の検索語で先に読んだ詳しい内容を, abcの行で使い回さないため)
  return JSON.parse(r.text).map(x => ({ id: q + "/" + x.id, title: x.title, copy: x.title }));
}
export function detail(row, ctx) { return "Due: 12/9\nProject: E2E\nDetail of " + row.title; }
'@
        if (Open-Launcher) {
            Clear-Input
            Type-Wait "e2edet " 2000
            $n = (Get-Log).Length
            $before = (Get-NetLog).Count
            Type-Wait "abc" 400
            Save-Screen "v38a 待つ間(前の結果のまま, 下の帯に Searching E2E detail…)" | Out-Null
            Check "v38a 止まってから呼ぶ" (Wait-Until { (Get-LogSince $n) -match 'ext: search "e2edet" after \d+ms' } 5000)
            Start-Sleep -Milliseconds 1500
            $calls = ([regex]::Matches((Get-LogSince $n), 'ext: search "e2edet" after \d+ms')).Count
            Write-Host "  searchの呼び出し: $calls 回, サーバー: $((Get-NetLog) -join ' / ')"
            Check "v38a 3文字続けて打っても呼ぶのは1回" ($calls -eq 1)
            $gets = @(Get-NetLog | Select-Object -Skip $before)
            Check "v38a サーバーへのGETも1回(最後の入力)" (($gets.Count -eq 1) -and ($gets[0] -eq "GET /search?q=abc"))
            Check "v38b 詳しい内容を読む" (Wait-Until { (Get-LogSince $n) -match 'ext: detail "e2edet" \d+ms \d+ chars' } 5000)
            $w = Get-Launcher
            Write-Host ("  幅: " + $w.Width)
            # Actionsのマシンは96DPIなので, DPIで割った幅はそのままの画素数
            Check "v38b ウィンドウが940に広がる" ($w -and $w.Width -ge 936 -and $w.Width -le 944)
            Start-Sleep -Milliseconds 300
            Save-Screen "v38b 右の欄に詳しい内容" | Out-Null
            Clear-Input; [E2E]::Press($VK.Back)
            Type-Wait "hikidashi settings" 1200
            $w = Get-Launcher
            Write-Host ("  幅(ふつうの検索): " + $w.Width)
            Check "v38c 詳しい内容のない行では680に戻る" ($w -and $w.Width -ge 676 -and $w.Width -le 684)
        } else { Check "v38a 窓が開く" $false }
        Close-Launcher
        Remove-Item (Join-Path $extDir "e2edet.js") -Force -ErrorAction SilentlyContinue
        Stop-NetServer $job
        Start-Sleep -Milliseconds 1000
        Check "v38 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # X30: 設定画面のExtensions. Set up の行から開くとその拡張の項目. 秘密はDPAPIでsecrets.datへ(config.tomlにもログにも書かない)
    Invoke-Case "v39 拡張の設定の項目と秘密" {
        Remove-Item (Join-Path $cfgDir "secrets.dat") -Force -ErrorAction SilentlyContinue
        Write-V1Ext "e2ekey" $keyJs
        $secret = "e2e-secret-123"
        if (Open-Launcher) {
            Clear-Input
            [E2E]::Type("e2ekey ")
            Wait-Until { (Get-Log) -match 'ext: needs setting "e2ekey" "token"' } 5000 | Out-Null
            Start-Sleep -Milliseconds 300
            [E2E]::Press($VK.Enter)
            $shown = Wait-Until { [bool](Get-SettingsWindow) } 6000
            Check "v39a 設定画面が開く" $shown
            if ($shown) {
                Start-Sleep -Milliseconds 1000
                Save-Screen "v39a Extensions(E2E keyを選び, Access tokenの欄)" | Out-Null
                $n = (Get-Log).Length
                Type-Wait $secret 300
                Save-Screen "v39b 秘密の欄は●●●" | Out-Null
                [E2E]::Press($VK.Tab)
                Check "v39b 保存のログ" (Wait-Until { (Get-LogSince $n) -match 'settings: ext "e2ekey" saved 1 values' } 4000)
                $dat = Join-Path $cfgDir "secrets.dat"
                Check "v39c secrets.datができる" (Wait-Until { Test-Path $dat } 3000)
                if (Test-Path $dat) {
                    $bytes = [IO.File]::ReadAllBytes($dat)
                    $a = [Text.Encoding]::ASCII.GetString($bytes); $u = [Text.Encoding]::Unicode.GetString($bytes)
                    Check "v39c secrets.datに秘密がそのまま入っていない" ((-not $a.Contains($secret)) -and (-not $u.Contains($secret)))
                }
                $cfg = Join-Path $cfgDir "config.toml"
                Check "v39c config.tomlに秘密が入っていない" (-not ((Get-Content $cfg -Raw) -match [regex]::Escape($secret)))
                [E2E]::Press($VK.F4, $VK.Alt)
                Wait-Until { -not (Get-SettingsWindow) } 3000 | Out-Null
            }
        } else { Check "v39a 窓が開く" $false }
        Close-Launcher
        if (Open-Launcher) {
            Clear-Input
            $n = (Get-Log).Length
            Type-Wait "e2ekey " 1500
            Check "v39d 保存したらSet up の行は出ない" ((Get-LogSince $n) -notmatch 'ext: needs setting "e2ekey"')
            Set-Clipboard -Value "before"
            [E2E]::Press($VK.Enter)
            $clip = { $c = Get-Clipboard -Raw; if ($c) { $c.TrimEnd() } else { "" } }
            Check "v39d 拡張に秘密が渡る(ctx.settings.token の長さ 14)" (Wait-Until { (& $clip) -eq "len 14" } 3000)
        } else { Check "v39d 窓が開く" $false }
        Close-Launcher
        Check "v39e ログ全体に秘密が入っていない" (-not ((Get-E2EFullLog) -match [regex]::Escape($secret)))
        Remove-Item (Join-Path $extDir "e2ekey.js") -Force -ErrorAction SilentlyContinue
        Start-Sleep -Milliseconds 1000
        Check "v39 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # X32: 拡張ごとにレーンで動く. 拡張Aの遅い操作の間も, 拡張Bの打つたびの検索は待たない
    Invoke-Case "v40 遅い操作の間もほかの拡張の検索" {
        $orig = Set-V1Config ""
        $job = Start-NetServer
        Write-V1Ext "e2elanea" @'
export const meta = { title: "E2E lane A", keyword: "e2elanea" };
export function items(ctx) {
  return [{ id: "s", title: "Slow target", kind: "text", value: "slow", actions: [{ title: "Slow", run: "slow" }] }];
}
export function slow(row, ctx) { const t = Date.now(); while (Date.now() - t < 3000) {} return { message: "Slow done" }; }
'@
        Write-V1Ext "e2elaneb" @'
export const meta = { title: "E2E lane B", keyword: "e2elaneb", net: ["http://127.0.0.1:18765/"] };
export function search(q, ctx) {
  if (!q) return [];
  const r = ctx.http({ url: "http://127.0.0.1:18765/search?q=" + encodeURIComponent(q) });
  return JSON.parse(r.text).map(x => ({ id: x.id, title: x.title, copy: x.title }));
}
'@
        $n = (Get-Log).Length
        if (Invoke-RowAction "e2elanea slow" "Slow") {
            Check "v40a 遅い操作が始まる" (Wait-Until { (Get-LogSince $n) -match 'ext: action "e2elanea" "Slow"' } 3000)
            Clear-Input; [E2E]::Press($VK.Back); Start-Sleep -Milliseconds 100
            [E2E]::Type("e2elaneb xy")
            Check "v40b ほかの拡張の検索が動く" (Wait-Until { (Get-LogSince $n) -match 'ext: search "e2elaneb" after \d+ms' } 2500)
            Check "v40b サーバーにGETが届く" (Wait-Until { (Get-NetLog) -contains "GET /search?q=xy" } 2000)
            Check "v40b GETが届いた時点でAの操作はまだ済んでいない" ((Get-LogSince $n) -notmatch 'ext: action "e2elanea" "Slow" ok')
            $l = Get-LogSince $n
            $bAt = $l.IndexOf('ext: search "e2elaneb" after'); $aAt = [regex]::Match($l, 'ext: action "e2elanea" "Slow" ok').Index
            $aDone = [regex]::IsMatch($l, 'ext: action "e2elanea" "Slow" ok')
            Write-Host "  B: $bAt, Aの終わり: $(if ($aDone) { $aAt } else { 'まだ' })"
            Check "v40c Bの検索がAの操作の終わりより前" (($bAt -ge 0) -and ((-not $aDone) -or ($bAt -lt $aAt)))
            Save-Screen "v40c 拡張Bの結果(Aの操作の間)" | Out-Null
            Check "v40d Aの操作も済む" (Wait-Until { (Get-LogSince $n) -match 'ext: action "e2elanea" "Slow" ok \d+ms' } 6000)
        } else { Check "v40a メニューにSlowがある" $false }
        Close-Launcher
        Remove-Item (Join-Path $extDir "e2elanea.js"), (Join-Path $extDir "e2elaneb.js") -Force -ErrorAction SilentlyContinue
        Stop-NetServer $job
        Restore-Config $orig
        Start-Sleep -Milliseconds 1000
        Check "v40 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # X32: 打ち直したら, 動いている検索と通信を打ち切る
    Invoke-Case "v41 打ち直したら打ち切る" {
        $slowLog = Join-Path $env:TEMP "e2e-net-slow.log"
        $job = Start-NetServer -Port 18766 -DelayMs 2000 -LogPath $slowLog
        Write-V1Ext "e2elanec" @'
export const meta = { title: "E2E lane C", keyword: "e2elanec", net: ["http://127.0.0.1:18766/"] };
export function search(q, ctx) {
  if (!q) return [];
  const r = ctx.http({ url: "http://127.0.0.1:18766/slow?q=" + encodeURIComponent(q) });
  return JSON.parse(r.text).map(x => ({ id: x.id, title: x.title, copy: x.title }));
}
'@
        if (Open-Launcher) {
            Clear-Input
            Type-Wait "e2elanec " 1500
            $n = (Get-Log).Length
            [E2E]::Type("a")
            $started = Wait-Until { (Get-NetLog $slowLog) -contains "GET /slow?q=a" } 3000
            Check "v41a 問い合わせが始まる" $started
            if ($started) {
                [E2E]::Type("b")
                $sw = [Diagnostics.Stopwatch]::StartNew()
                $cut = Wait-Until { ((Get-LogSince $n) -match 'ext: search "e2elanec" cancelled \d+ms') -and ((Get-LogSince $n) -match 'ext: http GET http://127\.0\.0\.1:18766/slow cancelled \d+ms') } 3000
                Write-Host ("  打ち切りのログまで: " + $sw.ElapsedMilliseconds + "ms")
                Check "v41b 1秒以内に打ち切る(検索と通信)" ($cut -and $sw.ElapsedMilliseconds -le 1000)
                Check "v41c 打ち直した入力の問い合わせが届く" (Wait-Until { (Get-NetLog $slowLog) -contains "GET /slow?q=ab" } 6000)
                # サーバーは1つずつしか受けないので, aの接続が閉じた(打ち切った)あとにabが届く
                $sl = @(Get-NetLog $slowLog)
                Write-Host ("  サーバーのログ: " + ($sl -join " / "))
                $closedAt = [array]::IndexOf($sl, "CLOSED /slow?q=a"); $abAt = [array]::IndexOf($sl, "GET /slow?q=ab")
                Check "v41c aの接続が閉じてからabが届く" (($closedAt -ge 0) -and ($abAt -gt $closedAt))
                Check "v41c その結果が返る" (Wait-Until { (Get-LogSince $n) -match 'ext: http GET http://127\.0\.0\.1:18766/slow 200 \d+ms' } 5000)
                Start-Sleep -Milliseconds 300
                Save-Screen "v41c Result ab の行" | Out-Null
                # 1行目は Result ab(copy: そのtitle). Enterでクリップボードに入る
                Set-Clipboard -Value "before"
                [E2E]::Press($VK.Enter)
                $clip = { $c = Get-Clipboard -Raw; if ($c) { $c.TrimEnd() } else { "" } }
                Check "v41c 1行目が Result ab" (Wait-Until { (& $clip) -eq "Result ab" } 3000)
            }
        } else { Check "v41a 窓が開く" $false }
        Close-Launcher
        Remove-Item (Join-Path $extDir "e2elanec.js") -Force -ErrorAction SilentlyContinue
        Stop-NetServer $job
        Start-Sleep -Milliseconds 1000
        Check "v41 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # ---- v1の11章の7(拡張の許可と一覧, --ext-test, キーワードのスクリプトの初回の確認. X33, X34)で使う道具 ----
    function Remove-V1Allowed([string]$Name) {
        if (-not (Test-Path $allowFile)) { return }
        $all = try { Get-Content $allowFile -Raw | ConvertFrom-Json -AsHashtable } catch { @{} }
        if ($all -and $all.ContainsKey($Name)) { $all.Remove($Name); $all | ConvertTo-Json -Depth 5 | Set-Content -Encoding utf8NoBOM $allowFile }
    }
    # Hikidashi.exe --ext-test を PowerShell の決まった呼び方(| Out-String)で動かす. 止まったときのために別のjobで30秒まで待つ. @{ Out; Code } を返す
    function Invoke-ExtTest([string[]]$Arguments) {
        $exeFull = (Resolve-Path $Exe).Path
        $Arguments = @("--ext-test") + @($Arguments)
        $j = Start-Job -ArgumentList $exeFull, $Arguments -ScriptBlock {
            param($exe, $argv)
            $o = (& $exe @argv | Out-String)
            [pscustomobject]@{ Out = $o; Code = $LASTEXITCODE }
        }
        if (-not (Wait-Job $j -Timeout 30)) { Stop-Job $j; Remove-Job $j -Force; Write-Host "  --ext-test が30秒で終わらない"; return [pscustomobject]@{ Out = ""; Code = -1 } }
        $r = Receive-Job $j; Remove-Job $j -Force
        Write-Host ("  --ext-test " + ($Arguments -join " ") + " -> exit " + $r.Code)
        Write-Host $r.Out
        return $r
    }

    # X34: --ext-test. 例(meta.examples)と作り物の応答で, 本当には通信せずに試す. 出力は呼んだ側へ. 合格0, 不合格1. extensions\AGENTS.md
    Invoke-Case "v42 --ext-test" {
        $tdir = Join-Path $env:TEMP "e2e-exttest"
        New-Item -ItemType Directory -Force -Path $tdir | Out-Null
        $good = Join-Path $tdir "e2etest.js"
        @'
export const meta = { api: 1, title: "E2E test", keyword: "e2etest", net: ["http://127.0.0.1:18765/"],
  examples: [
    { input: "abc", http: [{ url: "http://127.0.0.1:18765/search", json: [{ title: "Result abc" }] }], expect: ["Result abc"] },
    "plain"
  ] };
export function search(q, ctx) {
  if (q === "plain") return [{ title: "Plain " + q }];
  const r = ctx.http({ url: "http://127.0.0.1:18765/search?q=" + encodeURIComponent(q) });
  return JSON.parse(r.text).map(x => ({ title: x.title }));
}
'@ | Set-Content -Encoding utf8NoBOM $good
        $bad = Join-Path $tdir "e2ebad.js"
        @'
export const meta = { api: 1, keyword: "e2ebad" };
export function search(q) {
  return [{ title: q }));
}
'@ | Set-Content -Encoding utf8NoBOM $bad
        # 試しのHTTPのサーバーは立てない(本当に通信すれば失敗する)
        $r = Invoke-ExtTest @($good)
        $lines = @($r.Out -split "`r?`n" | Where-Object { $_ })
        Check "v42a 1行目" ($lines.Count -gt 0 -and $lines[0] -eq "e2etest.js: OK (api 1, keyword e2etest, search)")
        Check "v42a 集計" ($r.Out -match '(?m)^2 examples, 0 failed\s*$')
        Check "v42a 作り物の応答の行" ($r.Out -match 'Result abc')
        Check "v42a 終了コード0" ($r.Code -eq 0)
        $r = Invoke-ExtTest @($bad)
        $lines = @($r.Out -split "`r?`n" | Where-Object { $_ })
        Check "v42b 1行目" ($lines.Count -gt 0 -and $lines[0] -eq "e2ebad.js: FAILED")
        Check "v42b 場所(ファイル名:行)" ($r.Out -match 'e2ebad\.js:\d+')
        Check "v42b 最後の行が 1 error" ($lines.Count -gt 0 -and $lines[-1] -match '^1 error\s*$')
        Check "v42b 終了コード1" ($r.Code -eq 1)
        $r = Invoke-ExtTest @()
        Check "v42c ファイルがない使い方は終了コード2" ($r.Code -eq 2)
        Check "v42c 使い方を出す" ($r.Out -match 'usage: Hikidashi\.exe --ext-test')
        Start-Sleep -Milliseconds 500
        Check "v42c 動いているHikidashiは終わらない" (-not $script:E2EProc.HasExited)
        # AGENTS.md は起動したときと拡張のフォルダーを読み直したときに書く
        if (Open-Launcher) { Close-Launcher }
        $agents = Join-Path $extDir "AGENTS.md"
        Check "v42d extensions\AGENTS.md がある" (Wait-Until { Test-Path $agents } 5000)
        if (Test-Path $agents) {
            $first = (Get-Content $agents -TotalCount 1)
            Check "v42d 1行目" ($first -eq "<!-- Hikidashi writes this file. Your changes are replaced. -->")
            Check "v42d 試し方が書いてある" ((Get-Content $agents -Raw) -match '--ext-test')
        }
        Remove-Item $tdir -Recurse -Force -ErrorAction SilentlyContinue
        Check "v42 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # X33: 送り先(meta.net)を書いた拡張は, 初めて使うときに許可を聞く. 許可までは送らない. 宣言が増えたら聞き直す. 書かない拡張は聞かない. [extensions] off
    Invoke-Case "v43 拡張の許可とオン/オフ" {
        $orig = Set-V1Config ""
        $job = Start-NetServer
        Remove-V1Allowed "e2eperm"
        $permJs = @'
export const meta = { api: 1, title: "E2E perm", keyword: "e2eperm", net: [NET] };
export function search(q, ctx) {
  const r = ctx.http({ url: "http://127.0.0.1:18765/search?q=" + encodeURIComponent(q) });
  return JSON.parse(r.text).map(x => ({ title: x.title }));
}
'@
        Write-V1Ext "e2eperm" ($permJs.Replace("NET", '"http://127.0.0.1:18765/"')) -NoAllow
        Write-V1Ext "e2eplain" @'
export const meta = { api: 1, title: "E2E plain", keyword: "e2eplain" };
export function search(q) { return [{ title: "Plain row " + q }]; }
'@
        if (Open-Launcher) {
            Clear-Input
            $n = (Get-Log).Length
            [E2E]::Type("e2eperm abc")
            Check "v43a 許可を聞く" (Wait-Until { (Get-LogSince $n) -match 'ext: ask allow e2eperm' } 5000)
            Start-Sleep -Milliseconds 1000
            Check "v43a 許可の前は送らない" (@(Get-NetLog).Count -eq 0)
            Save-Screen "v43a Allow E2E perm? と中身の箱" | Out-Null
            [E2E]::Press($VK.Enter)
            Check "v43b 許可した" (Wait-Until { (Get-LogSince $n) -match 'ext: allowed e2eperm net=1 clipboard=no' } 3000)
            Check "v43b 許可のあと送る" (Wait-Until { (Get-NetLog) -contains "GET /search?q=abc" } 5000)
            Check "v43b ext-allowed.json に書く" ((Test-Path $allowFile) -and ((Get-Content $allowFile -Raw) -match '"e2eperm"'))
            Start-Sleep -Milliseconds 500
            Save-Screen "v43b 結果の行と下の帯 Allowed E2E perm" | Out-Null
            # 拡張の行が出ることは, Enterで選んだ行の検索のログで見る(クリップボードは, ほかが開いているとコピーが Access is denied になり揺れる)
            [E2E]::Press($VK.Enter)
            Check "v43b 許可のあと拡張の行が出る(Enterで選んだ行)" (Wait-Until { (Get-LogSince $n) -match 'search: enter "e2eperm abc" picked #1 copy "Result abc"' } 3000)
        } else { Check "v43a 窓が開く" $false }
        Close-Launcher
        # 送り先を1つ足した版(許可のファイルはそのまま)
        Write-V1Ext "e2eperm" ($permJs.Replace("NET", '"http://127.0.0.1:18765/", "http://127.0.0.1:18766/"')) -NoAllow
        if (Open-Launcher) {
            Clear-Input
            $n = (Get-Log).Length
            [E2E]::Type("e2eperm abc")
            Check "v43c 宣言が増えたら聞き直す" (Wait-Until { (Get-LogSince $n) -match 'ext: ask allow e2eperm' } 5000)
            Start-Sleep -Milliseconds 400
            Save-Screen "v43c wants to send to a new place と New の行" | Out-Null
        } else { Check "v43c 窓が開く" $false }
        Close-Launcher
        # 送り先を書かない拡張は聞かない
        if (Open-Launcher) {
            Clear-Input
            $n = (Get-Log).Length
            Type-Wait "e2eplain x" 1500
            Check "v43d 送り先のない拡張は聞かない" ((Get-LogSince $n) -notmatch 'ext: ask allow e2eplain')
            [E2E]::Press($VK.Enter)
            Check "v43d 拡張の行が出る(Enterで選んだ行)" (Wait-Until { (Get-LogSince $n) -match 'search: enter "e2eplain x" picked #1 copy "Plain row x"' } 3000)
        } else { Check "v43d 窓が開く" $false }
        Close-Launcher
        # オフ. 設定画面で保存すると [extensions] の表が書かれるので, 表を足さずに中の off を差し替える
        $n = (Get-Log).Length
        Set-V1ExtOff @("e2eplain")
        Check "v43e オフのログ" (Wait-Until { (Get-LogSince $n) -match 'ext: off e2eplain' } 8000)
        if (Open-Launcher) {
            Clear-Input
            $n = (Get-Log).Length
            Type-Wait "e2eplain x" 1500
            $l = Get-LogSince $n
            Check "v43e オフの拡張のキーワードはふつうの検索(検索のログ)" ($l -match 'search: "e2eplain x" mode ')
            Check "v43e オフの拡張の行は出ない" ($l -notmatch 'top "Plain row x"')
            Save-Screen "v43e オフの拡張のキーワードはふつうの検索" | Out-Null
        } else { Check "v43e 窓が開く" $false }
        Close-Launcher
        Remove-Item (Join-Path $extDir "e2eperm.js"), (Join-Path $extDir "e2eplain.js") -Force -ErrorAction SilentlyContinue
        Remove-V1Allowed "e2eperm"
        Restore-Config $orig
        Stop-NetServer $job
        Start-Sleep -Milliseconds 1000
        Check "v43 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # X33: 設定画面のExtensionsの一覧. 状態は OK, Needs setup, Not allowed, Error
    Invoke-Case "v44 設定画面のExtensions" {
        Remove-V1Allowed "e2eperm"
        # e2ekey の秘密は v37, v39 で保存していて, secrets.dat を消しても動いている間は覚えている. 保存したことのない別の名前にする
        Write-V1Ext "e2eneed" ($keyJs.Replace("e2ekey", "e2eneed").Replace("E2E key", "E2E need"))
        Write-V1Ext "e2eperm" @'
export const meta = { api: 1, title: "E2E perm", keyword: "e2eperm", net: ["http://127.0.0.1:18765/"] };
export function search(q, ctx) { return []; }
'@ -NoAllow
        Write-V1Ext "e2ebad" @'
export const meta = { api: 1, keyword: "e2ebad" };
export function search(q) {
  return [{ title: q }));
}
'@
        Write-V1Ext "e2eok" @'
export const meta = { api: 1, title: "E2E ok", keyword: "e2eok", examples: [{ input: "a", expect: ["Row a"] }] };
export function search(q) { return [{ title: "Row " + q }]; }
'@
        if (Open-Launcher) {
            Clear-Input
            $n = (Get-Log).Length
            [E2E]::Type("e2eneed ")
            Wait-Until { (Get-LogSince $n) -match 'ext: needs setting "e2eneed" "token"' } 5000 | Out-Null
            Start-Sleep -Milliseconds 300
            [E2E]::Press($VK.Enter)
            $shown = Wait-Until { [bool](Get-SettingsWindow) } 6000
            Check "v44a 設定画面が開く" $shown
            if ($shown) {
                $ok = Wait-Until { (Get-LogSince $n) -match 'settings: extensions [^\r\n]*e2ebad=Error' } 5000
                $line = ([regex]::Match((Get-LogSince $n), '(?m)settings: extensions [^\r\n]*')).Value
                Write-Host "  $line"
                Check "v44a 読めない拡張は Error" $ok
                Check "v44a 設定が要る拡張は Needs setup" ($line -match 'e2eneed=Needs setup')
                Check "v44a 許可していない拡張は Not allowed" ($line -match 'e2eperm=Not allowed')
                Check "v44a ふつうの拡張は OK" ($line -match 'e2eok=OK')
                Start-Sleep -Milliseconds 800
                Save-Screen "v44a Extensions の一覧(行の頭のチェックと状態)" | Out-Null
                [E2E]::Press($VK.F4, $VK.Alt)
                Wait-Until { -not (Get-SettingsWindow) } 3000 | Out-Null
            }
        } else { Check "v44a 窓が開く" $false }
        Close-Launcher
        foreach ($x in "e2eneed", "e2eperm", "e2ebad", "e2eok") { Remove-Item (Join-Path $extDir "$x.js") -Force -ErrorAction SilentlyContinue }
        Start-Sleep -Milliseconds 1000
        Check "v44 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # X33: キーワードのスクリプトも, 初めて動かすときと中身が変わったときに確かめる
    Invoke-Case "v45 キーワードのスクリプトの初回の確認" {
        $out = Join-Path $v1base "kwc-out.txt"
        Remove-Item $out -Force -ErrorAction SilentlyContinue
        $orig = Set-V1Config
        $kwc = Join-Path $v1scripts "e2e-kwc.ps1"
        Write-V1Script "e2e-kwc.ps1" @("title E2E kwc", "keyword e2ekwc") $out
        # 前の回の確かめが trusted.tsv に残っていても初回になるよう, このスクリプトの行を消す
        $tsv = Join-Path $cfgDir "trusted.tsv"
        if (Test-Path $tsv) {
            $keep = @(Get-Content $tsv | Where-Object { $_ -and -not $_.StartsWith("$kwc`t") })
            if ($keep.Count) { (($keep -join "`n") + "`n") | Set-Content -Encoding utf8NoBOM -NoNewline $tsv } else { Remove-Item $tsv -Force }
        }
        if (Open-Launcher) {
            $n = Enter-Fresh "e2ekwc"
            Start-Sleep -Milliseconds 900
            [E2E]::Press($VK.Enter)
            Check "v45a 初めては確認を出す" (Wait-Until { (Get-LogSince $n) -match 'scripts: confirm first run "E2E kwc"' } 3000)
            Start-Sleep -Milliseconds 1000
            Check "v45a 確認の間は動かない" (-not (Test-Path $out))
            Save-Screen "v45a This is the first time it runs と中身" | Out-Null
            [E2E]::Press($VK.Enter)
            Check "v45b もう一度Enterで覚える" (Wait-Until { (Get-LogSince $n) -match 'scripts: trusted "E2E kwc"' } 3000)
            Check "v45b 動く" (Wait-Until { Test-Path $out } 30000)
        } else { Check "v45a 窓が開く" $false }
        Close-Launcher
        Remove-Item $out -Force -ErrorAction SilentlyContinue
        Add-Content -Path $kwc -Value "# changed"
        if (Open-Launcher) {
            $n = Enter-Fresh "e2ekwc"
            Start-Sleep -Milliseconds 900
            [E2E]::Press($VK.Enter)
            Check "v45c 変わったらまた確認" (Wait-Until { (Get-LogSince $n) -match 'scripts: confirm first run "E2E kwc"' } 3000)
            Start-Sleep -Milliseconds 1000
            Check "v45c 確認の間は動かない" (-not (Test-Path $out))
            Save-Screen "v45c The script changed" | Out-Null
        } else { Check "v45c 窓が開く" $false }
        Close-Launcher
        Remove-Item $kwc -Force -ErrorAction SilentlyContinue
        Restore-Config $orig
        Start-Sleep -Milliseconds 1000
        Check "v45 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # X37: 拡張が本体のサービスを使う. 中身を読むもの(クリップボードの履歴など)は許可を聞く(ChatGPTだけの拡張は聞かないことは単体テストで見る. 行を選ぶと先読みでブラウザーが動くため)
    Invoke-Case "v46 サービスの許可とクリップボードの履歴" {
        $orig = Set-V1Config ""
        Remove-V1Allowed "e2ehist"
        Write-V1Ext "e2ehist" @'
export const meta = { api: 1, title: "E2E hist", keyword: "e2ehist", uses: ["clipboard-history"] };
export function search(q, ctx) {
  return ctx.clipboardHistory({ limit: 20 }).filter(e => e.text.includes(q)).map(e => ({ title: "hist " + e.text }));
}
'@ -NoAllow
        Set-Clipboard -Value "E2E-HIST-4711"
        Start-Sleep -Milliseconds 1000
        Set-Clipboard -Value "e2e"
        Start-Sleep -Milliseconds 800
        if (Open-Launcher) {
            Clear-Input
            $n = (Get-Log).Length
            [E2E]::Type("e2ehist 4711")
            Check "v46a 履歴を読む拡張は許可を聞く" (Wait-Until { (Get-LogSince $n) -match 'ext: ask allow e2ehist' } 5000)
            Start-Sleep -Milliseconds 400
            Save-Screen "v46a Allow E2E hist? と Reads your clipboard history" | Out-Null
            [E2E]::Press($VK.Enter)
            Check "v46b 許可した(uses)" (Wait-Until { (Get-LogSince $n) -match 'ext: allowed e2ehist net=0 clipboard=no uses=clipboard-history run=0' } 3000)
            Check "v46b ext-allowed.json に uses を書く" ((Test-Path $allowFile) -and ((Get-Content $allowFile -Raw) -match '"clipboard-history"'))
            Start-Sleep -Milliseconds 800
            Save-Screen "v46b 履歴の行" | Out-Null
            [E2E]::Press($VK.Enter)
            Check "v46c 履歴の行が出る(Enterで選んだ行)" (Wait-Until { (Get-LogSince $n) -match 'search: enter "e2ehist 4711" picked #1 copy "hist E2E-HIST-4711"' } 3000)
        } else { Check "v46a 窓が開く" $false }
        Close-Launcher
        Remove-Item (Join-Path $extDir "e2ehist.js") -Force -ErrorAction SilentlyContinue
        Remove-V1Allowed "e2ehist"
        Restore-Config $orig
        Start-Sleep -Milliseconds 1000
        Check "v46 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # X37: 書く操作は操作の戻り値に書く. { paste } は前のウィンドウに貼る. 宣言していないサービスと, 2つ同時はエラー
    Invoke-Case "v47 操作の戻り値で貼る" {
        $orig = Set-V1Config ""
        Write-V1Ext "e2epaste" @'
export const meta = { api: 1, title: "E2E paste", keyword: "e2epaste" };
export function search(q) {
  return [{ title: "paste " + q, actions: [
    { title: "Paste it", run: "doPaste" }, { title: "Ask GPT", run: "doGpt" }, { title: "Both", run: "doBoth" }] }];
}
export function doPaste(row) { return { paste: "E2E-PASTED-123" }; }
export function doGpt(row) { return { chatgpt: "hello" }; }
export function doBoth(row) { return { paste: "a", open: "https://example.com/" }; }
'@
        $dir = Join-Path $env:TEMP "e2e-paste"
        New-Item -ItemType Directory -Force -Path $dir | Out-Null
        $file = Join-Path $dir "ext-paste.txt"
        "" | Set-Content -NoNewline $file
        Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force
        Start-Process notepad.exe $file
        function Get-PasteNotepad { @(Get-Process notepad -ErrorAction SilentlyContinue | ForEach-Object { [E2E]::Windows($_.Id) } | Where-Object { $_.Title -like "*ext-paste*" }) | Select-Object -First 1 }
        $ok = Wait-Until { [bool](Get-PasteNotepad) } 10000
        Check "v47a メモ帳が開く" $ok
        if ($ok) { [E2E]::Focus((Get-PasteNotepad).Handle) | Out-Null; Start-Sleep -Milliseconds 500 }
        if ($ok -and (Open-Launcher)) {
            Clear-Input
            $n = (Get-Log).Length
            if (Invoke-RowAction "e2epaste x" "Paste it") {
                Check "v47a 貼った(ログ)" (Wait-Until { (Get-LogSince $n) -match 'ext: paste e2epaste 14 chars' } 5000)
                Check "v47a ランチャーが閉じる" (Wait-Until { -not (Get-Launcher) } 3000)
                Start-Sleep -Milliseconds 800
                [E2E]::Focus((Get-PasteNotepad).Handle) | Out-Null
                Start-Sleep -Milliseconds 300
                [E2E]::Press($VK.S, $VK.Ctrl)
                Check "v47a メモ帳に貼られた(保存したファイル)" (Wait-Until { (Get-Content $file -Raw -ErrorAction SilentlyContinue) -match 'E2E-PASTED-123' } 5000)
                Save-Screen "v47a メモ帳に貼った" | Out-Null
            } else { Check "v47a メニューに Paste it" $false }
        } elseif ($ok) { Check "v47a 窓が開く" $false }
        Close-Launcher
        Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force
        if (Open-Launcher) {
            Clear-Input
            $n = (Get-Log).Length
            if (Invoke-RowAction "e2epaste x" "Ask GPT") {
                Check "v47b uses に書いていない chatgpt はエラー" (Wait-Until { (Get-LogSince $n) -match 'ext: action "e2epaste" "Ask GPT" failed: [^\r\n]*Add "chatgpt" to meta\.uses' } 5000)
                Start-Sleep -Milliseconds 400
                Save-Screen "v47b Add chatgpt to meta.uses の帯" | Out-Null
            } else { Check "v47b メニューに Ask GPT" $false }
            Close-Launcher
            Open-Launcher | Out-Null
            Clear-Input
            $n = (Get-Log).Length
            if (Invoke-RowAction "e2epaste x" "Both") {
                Check "v47c 2つ同時はエラー" (Wait-Until { (Get-LogSince $n) -match 'ext: action "e2epaste" "Both" failed: [^\r\n]*Return only one of' } 5000)
            } else { Check "v47c メニューに Both" $false }
        } else { Check "v47b 窓が開く" $false }
        Close-Launcher
        Remove-Item (Join-Path $extDir "e2epaste.js") -Force -ErrorAction SilentlyContinue
        Restore-Config $orig
        Start-Sleep -Milliseconds 1000
        Check "v47 落ちない" (-not $script:E2EProc.HasExited)
    } { & $script:reset; Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force }

    # X37: 拡張がプロセスの一覧を読み, { kill } で終わらせる. 確認は今の kill と同じ(1回目のEnterは確かめるだけ)
    # v1(11章の8の2. T2): 確認を出すかは本体が今の k と同じ決まりで決める. 2つなら確かめ, 1つでウィンドウがあればすぐ終わらせる
    # 打った語(q)をidに入れ, 題が "ext-kill-<q>" で始まるメモ帳だけを終わらせる(e2ekill だけなら2つとも, e2ekill solo なら1つ)
    Invoke-Case "v48 拡張から終わらせる" {
        $orig = Set-V1Config ""
        Write-V1Ext "e2ekill" @'
export const meta = { api: 1, title: "E2E kill", keyword: "e2ekill", uses: ["processes", "kill"] };
export function search(q, ctx) {
  const pre = "ext-kill-" + q.trim();
  const n = ctx.processes().filter(p => p.title.startsWith(pre)).length;
  return [{ id: "q:" + q.trim(), title: "End test notepads", subtitle: n + " found", actions: [{ title: "End", run: "end" }] }];
}
export function end(row, ctx) {
  const pre = "ext-kill-" + row.id.slice(2);
  return { kill: ctx.processes().filter(p => p.title.startsWith(pre)).map(p => p.pid) };
}
'@
        $dir = Join-Path $env:TEMP "e2e-extkill"
        New-Item -ItemType Directory -Force -Path $dir | Out-Null
        "a" | Set-Content (Join-Path $dir "ext-kill-a.txt")
        "b" | Set-Content (Join-Path $dir "ext-kill-b.txt")
        Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force
        Start-Process notepad.exe (Join-Path $dir "ext-kill-a.txt")
        Start-Process notepad.exe (Join-Path $dir "ext-kill-b.txt")
        $two = Wait-Until { @(Get-Process notepad -ErrorAction SilentlyContinue | ForEach-Object { [E2E]::Windows($_.Id) } | Where-Object { $_.Title -like "ext-kill-*" }).Count -ge 2 } 10000
        Check "v48 メモ帳のウィンドウが2つ開く" $two
        $count = @(Get-Process notepad -ErrorAction SilentlyContinue | Where-Object { @([E2E]::Windows($_.Id) | Where-Object { $_.Title -like "ext-kill-*" }).Count -gt 0 }).Count
        Write-Host "  ext-kill のメモ帳のプロセス: $count"
        if ($two -and (Open-Launcher)) {
            Clear-Input
            $n = (Get-Log).Length
            Type-Wait "e2ekill " 1200
            [E2E]::Press($VK.Enter)
            $word = if ($count -eq 1) { "process" } else { "processes" }
            Check "v48a 1回目のEnterは確かめる(ログ)" (Wait-Until { (Get-LogSince $n) -match "ext: kill ask e2ekill $count $word" } 5000)
            Start-Sleep -Milliseconds 800
            Check "v48a 1回目のEnterではメモ帳が残る" (@(Get-Process notepad -ErrorAction SilentlyContinue).Count -ge $count)
            Save-Screen "v48a Press Enter again to end" | Out-Null
            [E2E]::Press($VK.Enter)
            Check "v48b 2回目のEnterで終わる" (Wait-Until { @(Get-Process notepad -ErrorAction SilentlyContinue | ForEach-Object { [E2E]::Windows($_.Id) } | Where-Object { $_.Title -like "ext-kill-*" }).Count -eq 0 } 5000)
            Check "v48b 終わらせたログ" (Wait-Until { (Get-LogSince $n) -match "ext: kill e2ekill ended $count failed 0" } 3000)
        } elseif ($two) { Check "v48 窓が開く" $false }
        Close-Launcher
        # T2: メモ帳1つ(ウィンドウあり)なら確かめずに1回目のEnterで終わらせる
        Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force
        "solo" | Set-Content (Join-Path $dir "ext-kill-solo.txt")
        Start-Process notepad.exe (Join-Path $dir "ext-kill-solo.txt")
        $one = Wait-Until { @(Get-Process notepad -ErrorAction SilentlyContinue | ForEach-Object { [E2E]::Windows($_.Id) } | Where-Object { $_.Title -like "ext-kill-solo*" }).Count -ge 1 } 10000
        Check "v48c メモ帳のウィンドウが1つ開く" $one
        if ($one -and (Open-Launcher)) {
            Clear-Input
            Type-Wait "e2ekill solo" 1200
            $n = (Get-Log).Length
            [E2E]::Press($VK.Enter)
            Check "v48c 1つなら1回目のEnterで終わる(ログ)" (Wait-Until { (Get-LogSince $n) -match "ext: kill e2ekill ended 1 failed 0" } 5000)
            Check "v48c 確かめない(ext: kill ask が出ない)" ((Get-LogSince $n) -notmatch "ext: kill ask")
            Check "v48c メモ帳が終わる" (Wait-Until { @(Get-Process notepad -ErrorAction SilentlyContinue | ForEach-Object { [E2E]::Windows($_.Id) } | Where-Object { $_.Title -like "ext-kill-solo*" }).Count -eq 0 } 5000)
        } elseif ($one) { Check "v48c 窓が開く" $false }
        Close-Launcher
        Remove-Item (Join-Path $extDir "e2ekill.js") -Force -ErrorAction SilentlyContinue
        Remove-V1Allowed "e2ekill"
        Restore-Config $orig
        Start-Sleep -Milliseconds 1000
        Check "v48 落ちない" (-not $script:E2EProc.HasExited)
    } { & $script:reset; Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force }

    # X36, X37: 拡張が宣言したプログラムを許可を得て動かす. typing: true なら打っている間も. シェルは宣言できない
    Invoke-Case "v49 拡張からプログラムを動かす" {
        $orig = Set-V1Config ""
        Remove-V1Allowed "e2erun"
        Write-V1Ext "e2erun" @'
export const meta = { api: 1, title: "E2E run", keyword: "e2erun",
  run: { find: { program: "where.exe", args: ["{name}"], typing: true } } };
export function search(q, ctx) {
  if (!q) return [];
  const r = ctx.run("find", { name: q });
  return r.stdout.split(/\r?\n/).filter(Boolean).map(l => ({ title: l.trim() }));
}
'@ -NoAllow
        Write-V1Ext "e2eshell" @'
export const meta = { api: 1, title: "E2E shell", keyword: "e2eshell",
  run: { ls: { program: "powershell.exe", args: ["-Command", "Get-ChildItem {dir}"] } } };
export function search(q, ctx) { return [{ title: "shell" }]; }
'@ -NoAllow
        if (Open-Launcher) {
            Clear-Input
            $n = (Get-Log).Length
            [E2E]::Type("e2erun notepad.exe")
            Check "v49a プログラムを動かす拡張は許可を聞く" (Wait-Until { (Get-LogSince $n) -match 'ext: ask allow e2erun' } 5000)
            Start-Sleep -Milliseconds 400
            Check "v49a 許可の前は動かさない" ((Get-LogSince $n) -notmatch 'ext: run e2erun\.find')
            Save-Screen "v49a Runs where.exe {name} と runs while you type" | Out-Null
            [E2E]::Press($VK.Enter)
            Check "v49b 許可した(run)" (Wait-Until { (Get-LogSince $n) -match 'ext: allowed e2erun net=0 clipboard=no uses=- run=1' } 3000)
            Check "v49b ext-allowed.json に run を書く" ((Test-Path $allowFile) -and ((Get-Content $allowFile -Raw) -match 'find=where\.exe \{name\} \[typing\]'))
            Check "v49b 打っている間に動かした" (Wait-Until { (Get-LogSince $n) -match 'ext: run e2erun\.find exit 0 \d+ms' } 5000)
            Start-Sleep -Milliseconds 500
            Save-Screen "v49b where.exe の出力の行" | Out-Null
            [E2E]::Press($VK.Enter)
            Check "v49c 出力が行になる(Enterで選んだ行)" (Wait-Until { (Get-LogSince $n) -match '(?i)search: enter "e2erun notepad\.exe" picked #1 copy "C:\\{1,2}Windows\\{1,2}System32\\{1,2}notepad\.exe"' } 3000)
        } else { Check "v49a 窓が開く" $false }
        Close-Launcher
        Check "v49d シェルは宣言できない(読み込みのエラー)" (Wait-Until { (Get-Log) -match 'ext: could not load e2eshell: powershell\.exe can run any command\. Use a script in the scripts folder instead\.' } 3000)
        Remove-Item (Join-Path $extDir "e2erun.js"), (Join-Path $extDir "e2eshell.js") -Force -ErrorAction SilentlyContinue
        Remove-V1Allowed "e2erun"
        Restore-Config $orig
        Start-Sleep -Milliseconds 1000
        Check "v49 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # X38: 読み込みの警告(meta.api がないなど)は ext: warning の行. could not load は読み込めなかったときだけ
    Invoke-Case "v50 読み込みの警告のログ" {
        $orig = Set-V1Config ""
        Write-V1Ext "e2eold" @'
export const meta = { title: "E2E old", keyword: "e2eold" };
export function search(q) { return [{ title: "old " + q }]; }
'@
        if (Open-Launcher) {
            Clear-Input
            $n = (Get-Log).Length
            Type-Wait "e2eold x" 1200
            [E2E]::Press($VK.Enter)
            Check "v50a api のない拡張も動く(Enterで選んだ行)" (Wait-Until { (Get-LogSince $n) -match 'search: enter "e2eold x" picked #1 copy "old x"' } 3000)
        } else { Check "v50a 窓が開く" $false }
        Close-Launcher
        $l = Get-Log
        Check "v50b 警告の行" ($l -match 'ext: warning e2eold: meta\.api is missing\. Add api: 1 to meta\.')
        Check "v50b could not load と出さない" ($l -notmatch 'ext: could not load e2eold')
        Remove-Item (Join-Path $extDir "e2eold.js") -Force -ErrorAction SilentlyContinue
        Restore-Config $orig
        Start-Sleep -Milliseconds 1000
        Check "v50 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # ---- v1の11章の8の2(予定, kill, クリップボードの履歴を同梱の拡張にする. X39, X40) ----
    # T1: 行に足す項目(icon, tag, dim, bold)と物の形の戻り値({ rows, select, top, status }). select: null ならEnterで何も起きない.
    # meta.itemsRefresh: "open" の拡張はキーワードに入るたびに items を読む. しるし, 薄い字, 太字, 下の帯は画像で見る
    Invoke-Case "v51 拡張の行の部品と開くたびに読む一覧" {
        $orig = Set-V1Config ""
        Write-V1Ext "e2eparts" @'
export const meta = { api: 1, title: "E2E parts", keyword: "e2ep" };
export function search(q) {
  const rows = [
    { id: "p1", title: "Parts one", subtitle: "icon calendar, tag Outlook", icon: "calendar", tag: "Outlook",
      actions: [{ title: "Act one", run: "act" }] },
    { id: "p2", title: "Parts two", subtitle: "icon clipboard, warn tag, bold", icon: "clipboard", tag: { text: "kill 2", warn: true },
      bold: [[0, 5]], subtitleBold: [[0, 4]], actions: [{ title: "Act two", run: "act" }] },
    { id: "p3", title: "Parts three", subtitle: "icon notepad, dim", icon: { file: "C:\\Windows\\System32\\notepad.exe" }, dim: true,
      actions: [{ title: "Act three", run: "act" }] }
  ];
  if (q.trim() === "none") return { rows: rows, select: null };
  return { rows: rows, select: 1, top: 0, status: "E2E-STATUS" };
}
export function act(row) { return { message: "Done " + row.title }; }
'@
        Write-V1Ext "e2eopen" @'
let n = 0;
export const meta = { api: 1, title: "E2E open", keyword: "e2eopen", itemsRefresh: "open" };
export function items(ctx) {
  n++;
  return [{ id: "o1", title: "Open read " + n, subtitle: "items", kind: "text", value: "open read" }];
}
'@
        if (Open-Launcher) {
            $n = Enter-Fresh "e2ep x"
            Check "v51a select と top を書いた結果のログ" (Wait-Until { (Get-LogSince $n) -match [regex]::Escape("ext: e2eparts showing 3 rows (top 0, selected 1)") } 5000)
            Start-Sleep -Milliseconds 500
            Save-Screen "v51a しるし(Outlook, クレイ色のkill 2), 太字, 薄い字, 2行目を選ぶ, 下の帯E2E-STATUS" | Out-Null
            $m = (Get-Log).Length
            [E2E]::Press($VK.Enter)
            Check "v51a Enterは選んだ2行目の操作" (Wait-Until { (Get-LogSince $m) -match 'ext: action "e2eparts" "Act two"' } 5000)
            Close-Launcher
        } else { Check "v51a 窓が開く" $false }
        if (Open-Launcher) {
            $n = Enter-Fresh "e2ep none"
            Check "v51b select: null の結果のログ" (Wait-Until { (Get-LogSince $n) -match 'ext: e2eparts showing 3 rows \(top \d+, selected -\)' } 5000)
            Start-Sleep -Milliseconds 500
            Save-Screen "v51b select null(何も選ばない)" | Out-Null
            $m = (Get-Log).Length
            [E2E]::Press($VK.Enter)
            Start-Sleep -Milliseconds 1500
            Check "v51b 何も選ばないときはEnterで操作が動かない" ((Get-LogSince $m) -notmatch 'ext: action "e2eparts"')
            Close-Launcher
        } else { Check "v51b 窓が開く" $false }
        if (Open-Launcher) {
            $n = Enter-Fresh "e2eopen "
            Check "v51c キーワードに入ると読む(1回目)" (Wait-Until { (Get-LogSince $n) -match 'ext: items e2eopen read on open \d+ rows \d+ms' } 8000)
            Start-Sleep -Milliseconds 500
            Save-Screen "v51c Open read 1" | Out-Null
            # 2回目は入り直した後のログだけを見る(1回目に2行出ても, 入り直して読まなければ落とす)
            $n2 = Enter-Fresh "e2eopen "
            $ok = Wait-Until { (Get-LogSince $n2) -match 'ext: items e2eopen read on open \d+ rows \d+ms' } 8000
            Write-Host ("  " + ((((Get-LogSince $n) -split "`n") | Where-Object { $_ -match "ext: items e2eopen" } | ForEach-Object { $_.Trim() }) -join " / "))
            Check "v51c もう一度入るとまた読む(2回目)" $ok
            Start-Sleep -Milliseconds 500
            Save-Screen "v51c Open read 2" | Out-Null
            Close-Launcher
        } else { Check "v51c 窓が開く" $false }
        Remove-Item (Join-Path $extDir "e2eparts.js"), (Join-Path $extDir "e2eopen.js") -Force -ErrorAction SilentlyContinue
        Restore-Config $orig
        Start-Sleep -Milliseconds 1000
        Check "v51 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # T2: ctx.clipboardHistory() の id と, 操作の戻り値 { clipboardHistory: { delete | paste: id } }.
    # delete は開いたまま同じ入力で search を呼び直し, paste はランチャーを閉じて前のウィンドウに貼る
    Invoke-Case "v52 拡張から履歴を消す, 貼る" {
        $orig = Set-V1Config ""
        # 履歴にない(消した)ときは "cb none" の行を出す. 行のidに履歴の項目のidを入れる(操作には id, title などだけが渡る)
        Write-V1Ext "e2ecb" @'
export const meta = { api: 1, title: "E2E cb", keyword: "e2ecb", uses: ["clipboard-history"] };
export function search(q, ctx) {
  const rows = ctx.clipboardHistory({ limit: 50 })
    .filter(e => e.text.startsWith("E2E-CB-") && e.text.includes(q.trim()))
    .map(e => ({ id: String(e.id), title: "cb " + e.text,
      actions: [{ title: "Delete item", run: "del" }, { title: "Paste item", run: "paste" }] }));
  if (rows.length === 0) rows.push({ title: "cb none" });
  return rows;
}
export function del(row) { return { clipboardHistory: { delete: Number(row.id) } }; }
export function paste(row) { return { clipboardHistory: { paste: Number(row.id) } }; }
'@
        Set-Clipboard -Value "E2E-CB-5821"
        Start-Sleep -Milliseconds 1000
        Set-Clipboard -Value "E2E-CB-9034"
        Start-Sleep -Milliseconds 1000
        Set-Clipboard -Value "e2e"
        Start-Sleep -Milliseconds 800
        if (Open-Launcher) {
            $n = (Get-Log).Length
            if (Invoke-RowAction "e2ecb 5821" "Delete item") {
                Check "v52a 履歴から消す(ログ)" (Wait-Until { (Get-LogSince $n) -match 'ext: clipboard-history delete e2ecb' } 5000)
                Start-Sleep -Milliseconds 1500
                Check "v52a ランチャーは開いたまま" ([bool](Get-Launcher))
                Save-Screen "v52a 消したあと(cb noneの行)" | Out-Null
                # 呼び直した結果に消した行がない: Enterで選んだ行が "cb none"(消した行が残っていればEnterで Delete item が動く)
                $m = (Get-Log).Length
                [E2E]::Press($VK.Enter)
                Check "v52a 消した行が一覧から消える(Enterで選んだ行)" (Wait-Until { (Get-LogSince $m) -match 'search: enter "e2ecb 5821" picked #1 copy "cb none"' } 3000)
            } else { Check "v52a メニューに Delete item" $false }
        } else { Check "v52a 窓が開く" $false }
        Close-Launcher
        # 貼る先のメモ帳(ランチャーを出す前のウィンドウ)
        $dir = Join-Path $env:TEMP "e2e-cbpaste"
        New-Item -ItemType Directory -Force -Path $dir | Out-Null
        $file = Join-Path $dir "e2e-cbpaste.txt"
        "" | Set-Content -NoNewline $file
        Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force
        Start-Process notepad.exe $file
        function Get-CbNotepad { @(Get-Process notepad -ErrorAction SilentlyContinue | ForEach-Object { [E2E]::Windows($_.Id) } | Where-Object { $_.Title -like "*e2e-cbpaste*" }) | Select-Object -First 1 }
        $ok = Wait-Until { [bool](Get-CbNotepad) } 10000
        Check "v52b メモ帳が開く" $ok
        if ($ok) { [E2E]::Focus((Get-CbNotepad).Handle) | Out-Null; Start-Sleep -Milliseconds 500 }
        if ($ok -and (Open-Launcher)) {
            $n = (Get-Log).Length
            if (Invoke-RowAction "e2ecb 9034" "Paste item") {
                Check "v52b 履歴の項目を貼る(ログ)" (Wait-Until { (Get-LogSince $n) -match 'ext: clipboard-history paste e2ecb' } 5000)
                Check "v52b ランチャーが閉じる" (Wait-Until { -not (Get-Launcher) } 3000)
                Start-Sleep -Milliseconds 800
                [E2E]::Focus((Get-CbNotepad).Handle) | Out-Null
                Start-Sleep -Milliseconds 300
                [E2E]::Press($VK.S, $VK.Ctrl)
                Check "v52b メモ帳に E2E-CB-9034 が貼られた(保存したファイル)" (Wait-Until { (Get-Content $file -Raw -ErrorAction SilentlyContinue) -match 'E2E-CB-9034' } 5000)
                Save-Screen "v52b メモ帳に貼った" | Out-Null
            } else { Check "v52b メニューに Paste item" $false }
        } elseif ($ok) { Check "v52b 窓が開く" $false }
        Close-Launcher
        Remove-Item (Join-Path $extDir "e2ecb.js") -Force -ErrorAction SilentlyContinue
        Remove-V1Allowed "e2ecb"
        Restore-Config $orig
        Start-Sleep -Milliseconds 1000
        Check "v52 落ちない" (-not $script:E2EProc.HasExited)
    } { & $script:reset; Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force }

    # T4: クリップボードの履歴のモード(cb)は同梱の拡張 clipboard.js の行. Enterで前のウィンドウに貼る
    Invoke-Case "v53 cbのモードで貼る" {
        Set-Clipboard -Value "E2E-CB-7716"
        Start-Sleep -Milliseconds 1000
        Set-Clipboard -Value "e2e"
        Start-Sleep -Milliseconds 800
        $dir = Join-Path $env:TEMP "e2e-cbmode"
        New-Item -ItemType Directory -Force -Path $dir | Out-Null
        $file = Join-Path $dir "e2e-cbmode.txt"
        "" | Set-Content -NoNewline $file
        Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force
        Start-Process notepad.exe $file
        function Get-CbModeNotepad { @(Get-Process notepad -ErrorAction SilentlyContinue | ForEach-Object { [E2E]::Windows($_.Id) } | Where-Object { $_.Title -like "*e2e-cbmode*" }) | Select-Object -First 1 }
        $ok = Wait-Until { [bool](Get-CbModeNotepad) } 10000
        Check "v53 メモ帳が開く" $ok
        if ($ok) { [E2E]::Focus((Get-CbModeNotepad).Handle) | Out-Null; Start-Sleep -Milliseconds 500 }
        if ($ok -and (Open-Launcher)) {
            Clear-Input; [E2E]::Press($VK.Back); Start-Sleep -Milliseconds 200
            Type-Wait "cb " 1200
            Save-Screen "v53 cbの一覧" | Out-Null
            # 前にコピーした E2E-CB-7716 の行に絞る
            Type-Wait "7716" 1200
            Save-Screen "v53 cb 7716" | Out-Null
            $n = (Get-Log).Length
            [E2E]::Press($VK.Enter)
            Check "v53 Enterで貼る(ログ)" (Wait-Until { (Get-LogSince $n) -match 'ext: clipboard-history paste clipboard' } 5000)
            Check "v53 ランチャーが閉じる" (Wait-Until { -not (Get-Launcher) } 3000)
            Start-Sleep -Milliseconds 800
            [E2E]::Focus((Get-CbModeNotepad).Handle) | Out-Null
            Start-Sleep -Milliseconds 300
            [E2E]::Press($VK.S, $VK.Ctrl)
            Check "v53 メモ帳に E2E-CB-7716 が貼られた(保存したファイル)" (Wait-Until { (Get-Content $file -Raw -ErrorAction SilentlyContinue) -match 'E2E-CB-7716' } 5000)
            Save-Screen "v53 メモ帳に貼った" | Out-Null
        } elseif ($ok) { Check "v53 窓が開く" $false }
        Close-Launcher
        Check "v53 落ちない" (-not $script:E2EProc.HasExited)
    } { & $script:reset; Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force }

    # X44, X48: 許可の箱とスクリプトの確認の箱の長い行は, 区切り(空白と\の後ろ)で折り返す. 折り返した行数はログの preview: N lines
    Invoke-Case "v56 許可の箱と確認の箱の折り返し" {
        $orig = Set-V1Config ""
        Remove-V1Allowed "e2ewrap"
        Write-V1Ext "e2ewrap" @'
export const meta = { api: 1, title: "E2E wrap", keyword: "e2ewrap",
  run: { sim: { program: "C:\\Program Files\\Example Labs\\SimRunner 4\\bin\\simrunner.exe",
    args: ["--config", "{file}", "--out", "D:\\work\\simulation results\\{name}.csv", "--threads", "8", "--log", "C:\\Users\\Public\\Documents\\SimRunner\\logs\\simrunner-e2e.log", "--quiet"] } } };
export function search(q, ctx) { return [{ title: "wrap " + q }]; }
'@ -NoAllow
        if (Open-Launcher) {
            Clear-Input
            $n = (Get-Log).Length
            [E2E]::Type("e2ewrap x")
            Check "v56a 許可を聞く" (Wait-Until { (Get-LogSince $n) -match 'ext: ask allow e2ewrap' } 5000)
            # 折り返さなければ3行(Runs, {…} is filled, Can't read). 長いRunsが3行以上に折れる
            $got = Wait-Until { (Get-LogSince $n) -match 'preview: (\d+) lines, showing (\d+)' } 3000
            $m = [regex]::Match((Get-LogSince $n), 'preview: (\d+) lines, showing (\d+)')
            Write-Host ("  " + $m.Value)
            Check "v56a 許可の箱のRunsの行が折れて5行以上になり, 全部見せる" ($got -and [int]$m.Groups[1].Value -ge 5 -and $m.Groups[1].Value -eq $m.Groups[2].Value)
            Start-Sleep -Milliseconds 400
            Save-Screen "v56a 許可の箱の折り返し" | Out-Null
            [E2E]::Press($VK.Esc)
        } else { Check "v56a 窓が開く" $false }
        Close-Launcher
        Remove-Item (Join-Path $extDir "e2ewrap.js") -Force -ErrorAction SilentlyContinue
        Remove-V1Allowed "e2ewrap"

        # キーワードのスクリプトの初回の確認: 長い1行が4文字下げて折れる
        New-Item -ItemType Directory -Force -Path $v1scripts | Out-Null
        $kw = Join-Path $v1scripts "e2e-wrapk.ps1"
        $long = 'robocopy "\\fileserver01\share\measurements\2026\RF team\raw" "D:\work\measurements\raw" /MIR /R:2 /W:5 /XD "~snapshot" ".tmp" /LOG+:"C:\Users\Public\Documents\sync\robocopy-e2e.log" /NP /NDL /NFL'
        (@("# @hikidashi.title E2E wrapk", "# @hikidashi.keyword e2ewrapk", 'param([string]$Query)', "# $long", '"done"') -join "`r`n") | Set-Content -Encoding utf8 $kw
        $tsv = Join-Path $cfgDir "trusted.tsv"
        if (Test-Path $tsv) {
            $keep = @(Get-Content $tsv | Where-Object { $_ -and -not $_.StartsWith("$kw`t") })
            if ($keep.Count) { (($keep -join "`n") + "`n") | Set-Content -Encoding utf8NoBOM -NoNewline $tsv } else { Remove-Item $tsv -Force }
        }
        if (Open-Launcher) {
            $n = Enter-Fresh "e2ewrapk"
            Start-Sleep -Milliseconds 900
            [E2E]::Press($VK.Enter)
            Check "v56b 初めては確認を出す" (Wait-Until { (Get-LogSince $n) -match 'scripts: confirm first run "E2E wrapk"' } 3000)
            $m = [regex]::Match((Get-LogSince $n), 'preview: (\d+) lines, showing (\d+)')
            Write-Host ("  " + $m.Value)
            # 中身は5行. 長い行が折れて7行以上になる
            Check "v56b 確認の箱の長い行が折れて7行以上になる" ($m.Success -and [int]$m.Groups[1].Value -ge 7)
            Start-Sleep -Milliseconds 400
            Save-Screen "v56b 確認の箱の折り返し" | Out-Null
            [E2E]::Press($VK.Esc)
        } else { Check "v56b 窓が開く" $false }
        Close-Launcher
        Remove-Item $kw -Force -ErrorAction SilentlyContinue
        Restore-Config $orig
        Start-Sleep -Milliseconds 1000
        Check "v56 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # X42, X49(v1の11章の8の3. T2): ファイルとフォルダーを開く処理は使い捨てのスレッドで行う. 届かないサーバーのパスは開かずに
    # 下の帯に赤字で Server not responding を出し, 窓は出したまま. 開いている間も入力欄に打てる. ローカルのファイルとフォルダーは今までどおり開いて窓が隠れる.
    # 下の帯の字は画面から読めないので, 失敗のログ(理由は下の帯と同じ文)と画像で見る
    function Close-V57Explorer { try { @((New-Object -ComObject Shell.Application).Windows()) | Where-Object { $_.LocationURL -like "*v57dir*" } | ForEach-Object { $_.Quit() } } catch { } }
    Invoke-Case "v57 開く処理で画面が止まらない" {
        $unc = "\\192.0.2.1\share\e2e.txt"
        $base = "C:\e2e-roots\v57"
        $file = Join-Path $base "v57file.txt"
        $dir = Join-Path $base "v57dir"
        New-Item -ItemType Directory -Force -Path $dir | Out-Null
        "v57" | Set-Content $file
        Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force
        if (Open-Launcher) {
            Clear-Input; [E2E]::Press($VK.Back); Start-Sleep -Milliseconds 200
            [E2E]::Type($unc)
            Start-Sleep -Milliseconds 500
            $w = Get-Launcher
            $edit = if ($w) { [E2E]::Child($w.Handle, "Edit") } else { [IntPtr]::Zero }
            Write-Host ("  入力欄(Enterの前): " + $(if ($edit -ne [IntPtr]::Zero) { [E2E]::Text($edit) } else { "(入力欄が見つからない)" }))
            $n = (Get-Log).Length
            $sw = [Diagnostics.Stopwatch]::StartNew()
            [E2E]::Press($VK.Enter)
            # Enterを押してから1秒の間に x を打つ(画面のスレッドが止まっていれば, 入力欄に入らない)
            Start-Sleep -Milliseconds 300
            [E2E]::Type("x")
            $typedMs = $sw.ElapsedMilliseconds
            Check "v57b Enterから1秒の間に x を打った" ($typedMs -le 1000)
            Start-Sleep -Milliseconds 200
            Save-Screen "v57b 開いている間(下の帯に Opening e2e.txt…. 届かないと分かっていればすぐ失敗の帯)" | Out-Null
            # 入力欄(主な窓の子のEdit)を読む. 止まっていればWM_GETTEXTが返らない. 待つのはログと同じEnterから3秒まで
            # 接続の確かめ(最長2秒)が画面のスレッドで動いていれば, x は失敗のログが出たあとに入る. x が入った時点で失敗のログがまだないことも見る
            $failRe = 'open: failed "' + [regex]::Escape($unc) + '" \d+ms: ' + [regex]::Escape('Server not responding: \\192.0.2.1')
            $script:v57FailBeforeX = $null
            $xok = ($edit -ne [IntPtr]::Zero) -and (Wait-Until { $t = [E2E]::Text($edit); $hit = ($null -ne $t) -and $t.StartsWith($unc) -and $t.EndsWith("x"); if ($hit) { $script:v57FailBeforeX = [bool]((Get-LogSince $n) -match $failRe) }; $hit } ([Math]::Max(1, 3000 - [int]$sw.ElapsedMilliseconds)))
            $xMs = $sw.ElapsedMilliseconds
            $failOk = Wait-Until { (Get-LogSince $n) -match $failRe } ([Math]::Max(1, 3000 - [int]$sw.ElapsedMilliseconds))
            $failMs = $sw.ElapsedMilliseconds
            $l = Get-LogSince $n
            Write-Host ("  x: ${xMs}ms, 失敗のログ: ${failMs}ms, 入力欄: " + $(if ($edit -ne [IntPtr]::Zero) { [E2E]::Text($edit) } else { "" }))
            Write-Host ("  " + ((($l -split "`n") | Where-Object { $_ -match "open: |error: |net: |stuck" } | ForEach-Object { $_.Trim() }) -join " / "))
            Check "v57b Enterから1秒の間に打った x が入力欄の終わりに入る(画面が止まっていない)" $xok
            Check "v57b x は開く処理の失敗のログより先に入力欄に入る(接続の確かめを画面のスレッドで待っていない)" ($xok -and ($script:v57FailBeforeX -eq $false))
            Check "v57a 開き始めのログ" ($l -match ('open: start "' + [regex]::Escape($unc) + '"'))
            Check "v57a 3秒以内に open: failed ... Server not responding: \\192.0.2.1 のログ" $failOk
            Check "v57a Not found は出さない" (-not ($l -match "Not found: "))
            Check "v57a 窓は出たまま" ([bool](Get-Launcher))
            Start-Sleep -Milliseconds 300
            Save-Screen "v57a 下の帯に赤字 Server not responding: \\192.0.2.1(窓は出たまま)" | Out-Null
        } else { Check "v57a 窓が開く" $false }
        Close-Launcher
        Start-Sleep -Milliseconds 500
        # ローカルのファイルとフォルダーは開いて窓が隠れる(開き終わってから隠れるので, 消えるまで待つ)
        foreach ($p in @(@($file, "v57c ローカルのファイル"), @($dir, "v57d ローカルのフォルダー"))) {
            $path = $p[0]; $name = $p[1]
            if (-not (Open-Launcher)) { Check "$name 窓が開く" $false; continue }
            Clear-Input; [E2E]::Press($VK.Back); Start-Sleep -Milliseconds 200
            [E2E]::Type($path)
            Start-Sleep -Milliseconds 1200
            $n = (Get-Log).Length
            [E2E]::Press($VK.Enter)
            $e = [regex]::Escape('"' + $path + '"')
            Check "$name を開く(open: done のログ)" (Wait-Until { (Get-LogSince $n) -match ('open: done ' + $e + ' \d+ms') } 10000)
            Check "$name を開いたら窓が隠れる" (Wait-Until { -not (Get-Launcher) } 5000)
            $l = Get-LogSince $n
            Write-Host ("  " + ((($l -split "`n") | Where-Object { $_ -match "open: |error: " } | ForEach-Object { $_.Trim() }) -join " / "))
            Check "$name 開き始めのログ" ($l -match ('open: start ' + $e))
            # 開いたメモ帳とエクスプローラーの窓が出るのを待ってから閉じる(残すと次のケースの前に出る)
            if ($path -eq $dir) {
                Check "$name エクスプローラーが v57dir を開く" (Wait-Until { @(@((New-Object -ComObject Shell.Application).Windows()) | Where-Object { $_.LocationURL -like "*v57dir*" }).Count -gt 0 } 5000)
            } else {
                Check "$name メモ帳が v57file.txt を開く" (Wait-Until { @(Get-Process notepad -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowTitle -like "*v57file*" }).Count -ge 1 } 5000)
            }
            Start-Sleep -Milliseconds 500
            Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force
            Close-V57Explorer
            Close-Launcher
        }
        Check "v57 落ちない" (-not $script:E2EProc.HasExited)
    } { & $script:reset; Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force; Close-V57Explorer }

    # ---- v1-alias-move-ws(X51〜X53): エイリアスのタブとグループ, 設定の書き出しと読み込み, ワークスペース ----
    # 設定画面を開いて, その窓を返す. 開かなければ$null
    function Open-SettingsWindow {
        if (-not (Open-Launcher)) { return $null }
        Clear-Input
        Type-Wait "hikidashi settings" 800
        [E2E]::Press($VK.Enter)
        if (-not (Wait-Until { [bool](Get-SettingsWindow) } 6000)) { return $null }
        return (Get-SettingsWindow)
    }
    # 設定画面の見えているLISTBOXのうち, 行の語が$Prefixで始まるもの(エイリアスの一覧). 左の区分の一覧は当たらない
    function Find-AliasList($w, [string]$Prefix = "e2eg-") {
        foreach ($c in @([E2E]::VisibleChildren($w.Handle) | Where-Object { $_.ClassName -eq "ListBox" })) {
            $t = [E2E]::ListTexts($c.Handle)
            if ($t -and @($t | Where-Object { $_.StartsWith($Prefix) }).Count -gt 0) { return $c }
        }
        return $null
    }
    # 一覧の行の語(行の文字のタブより前)を, 決めた並びになるまで待つ. 最後に読んだ並びを出す
    function Wait-AliasWords($w, [string[]]$Expect, [int]$Ms = 3000) {
        $want = $Expect -join "|"
        $script:aliasWords = ""
        $ok = Wait-Until {
            $l = Find-AliasList $w
            $t = if ($l) { [E2E]::ListTexts($l.Handle) } else { $null }
            $script:aliasWords = if ($t) { @($t | ForEach-Object { ($_ -split "`t")[0] }) -join "|" } else { "" }
            $script:aliasWords -eq $want
        } $Ms
        Write-Host "  一覧: $script:aliasWords"
        return $ok
    }
    # 左の区分の1つ目(General)を押してEndで最後(Extensions)へ行き, 1つ上のAliasesを開く(ケース4と同じ). エイリアスの一覧が出るまで待つ
    function Open-AliasesPage($w) {
        for ($i = 0; $i -lt 2; $i++) {
            [E2E]::Click($w.X + 60, $w.Y + 70, $false)
            Start-Sleep -Milliseconds 300
            [E2E]::Press(0x23) # End
            Start-Sleep -Milliseconds 300
            [E2E]::Press(0x26) # Up
            if (Wait-Until { [bool](Find-AliasList $w) } 3000) { return $true }
        }
        return $false
    }
    function Get-AliasEditor { Get-AppWindows | Where-Object { $_.Title -like "Add alias*" -or $_.Title -like "エイリアスを追加*" } | Select-Object -First 1 }
    # Aliasesのページの見えているAddを押し, 足す窓を返す
    function Open-AddAlias($w) {
        $add = Find-Child $w '^(Add|追加)$' "Button"
        if (-not $add) { Write-Host "  Addのボタンが見つからない"; return $null }
        Click-Child $add
        if (-not (Wait-Until { [bool](Get-AliasEditor) } 4000)) { return $null }
        return (Get-AliasEditor)
    }
    # 足す窓の欄を押して打つ. 欄は左の名前($Label)の右にある(名前の幅はFORM_L-8, 欄はFORM_Lから. 入力欄は欄の10px内側)
    function Set-EditorField($e, [string]$Label, [string]$Text) {
        $l = Find-Child $e ('^' + [regex]::Escape($Label) + '$') "Static"
        if (-not $l) { Write-Host "  欄の名前 $Label が見つからない"; return $false }
        [E2E]::Click($l.X + $l.Width + 60, [int]($l.Y + $l.Height / 2), $false)
        Start-Sleep -Milliseconds 150
        [E2E]::Type($Text)
        return $true
    }
    # Groupの欄(CBS_DROPDOWNのコンボボックス. 足す窓に1つだけ)
    function Get-EditorGroupBox($e) { Find-Child $e '.*' "ComboBox" }
    # Groupの欄を押し, 中の字を全部選んでから打つ(打ち替える)
    function Set-EditorGroup($e, [string]$Text) {
        $cb = Get-EditorGroupBox $e
        if (-not $cb) { Write-Host "  Groupの欄(ComboBox)が見つからない"; return $false }
        [E2E]::Click($cb.X + 30, [int]($cb.Y + $cb.Height / 2), $false)
        Start-Sleep -Milliseconds 150
        [E2E]::Press(0x23) # End
        [E2E]::Press(0x24, $VK.Shift) # Shift+Home
        [E2E]::Type($Text)
        return $true
    }
    # OKを押して, 足す窓が閉じるのを待つ
    function Submit-AliasEditor($e) {
        $ok = Find-Child $e '^OK$' "Button"
        if ($ok) { Click-Child $ok } else { [E2E]::Press($VK.Enter) }
        return (Wait-Until { -not (Get-AliasEditor) } 3000)
    }
    # config.tomlの塊のうち, 見出しが$Headで, 中身が$Patternに合うもの(なければ$null)
    function Find-TomlBlock([string]$Head, [string]$Pattern) {
        $t = Get-Content (Join-Path $cfgDir "config.toml") -Raw -ErrorAction SilentlyContinue
        if (-not $t) { return $null }
        @(Get-TomlBlocks $t | Where-Object { $_.Head -eq $Head -and $_.Body -match $Pattern }) | Select-Object -First 1
    }
    # Hikidashi.exe を引数つきで動かす(書き出しと読み込みの引数. 別のjobで60秒まで待つ). 標準エラーも受け取る. @{ Out; Code } を返す
    function Invoke-HikidashiCli([string[]]$Arguments, [int]$Sec = 60) {
        $exeFull = (Resolve-Path $Exe).Path
        $j = Start-Job -ArgumentList $exeFull, $Arguments -ScriptBlock {
            param($exe, $argv)
            $o = (& $exe @argv 2>&1 | Out-String)
            [pscustomobject]@{ Out = $o; Code = $LASTEXITCODE }
        }
        if (-not (Wait-Job $j -Timeout $Sec)) { Stop-Job $j; Remove-Job $j -Force; Write-Host "  Hikidashi.exe $($Arguments -join ' ') が${Sec}秒で終わらない"; return [pscustomobject]@{ Out = ""; Code = -1 } }
        $r = Receive-Job $j; Remove-Job $j -Force
        Write-Host ("  Hikidashi.exe " + ($Arguments -join " ") + " -> exit " + $r.Code)
        if ("$($r.Out)".Trim()) { Write-Host $r.Out }
        return $r
    }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    function Get-ZipEntries([string]$Zip) {
        $z = [IO.Compression.ZipFile]::OpenRead($Zip)
        try { @($z.Entries | ForEach-Object { $_.FullName }) } finally { $z.Dispose() }
    }
    # zipの中の1つのファイルの中身(UTF-8). なければ$null
    function Read-ZipText([string]$Zip, [string]$Name) {
        $z = [IO.Compression.ZipFile]::OpenRead($Zip)
        try {
            $e = $z.Entries | Where-Object { $_.FullName -eq $Name } | Select-Object -First 1
            if (-not $e) { return $null }
            $r = New-Object IO.StreamReader($e.Open(), [Text.Encoding]::UTF8)
            try { $r.ReadToEnd() } finally { $r.Dispose() }
        } finally { $z.Dispose() }
    }
    # メモ帳の見えている窓のうち, 題が$Likeに合う1つ目
    function Get-NotepadWindow([string]$Like = "*") { @(Get-Process notepad -ErrorAction SilentlyContinue | ForEach-Object { [E2E]::Windows($_.Id) } | Where-Object { $_.Title -like $Like }) | Select-Object -First 1 }
    # エクスプローラーのフォルダーの窓(Shell.Application). 場所(LocationURL)が$Likeに合うもの
    function Get-ShellWindows([string]$Like = "*") { try { @(@((New-Object -ComObject Shell.Application).Windows()) | Where-Object { $_ -and "$($_.LocationURL)" -like $Like }) } catch { @() } }
    function Close-ShellWindows([string]$Like = "*", [long[]]$Keep = @()) { foreach ($s in (Get-ShellWindows $Like)) { if ($Keep -notcontains [long]$s.HWND) { try { $s.Quit() } catch { } } } }
    # 窓の位置と大きさ(x, y, 幅, 高さ)が, 決めた値から$Tolピクセルの内か
    function Test-Rect($r, [int[]]$Want, [int]$Tol = 8) {
        if (-not $r -or $r.Count -lt 4) { return $false }
        for ($i = 0; $i -lt 4; $i++) { if ([Math]::Abs($r[$i] - $Want[$i]) -gt $Tol) { return $false } }
        return $true
    }

    # X52(T1): 設定画面のAliasesのページの種類のタブとグループのボタン. Foldersのタブでフォルダーの別名だけ, グループのボタンでそのグループだけになる.
    # 足す画面のGroupの欄: タブとグループを選んで足すと初めの種類とグループがそれになり, フォルダーの別名は[[command]]のgroup, アプリの別名は[alias_group]に書く
    # 一覧は設定画面のLISTBOX(エイリアスの一覧)の行を読む. タブとグループのボタンは, 文字(Folders 4, e2e案件 2など)の見えている部品を探して押す
    Invoke-Case "v58 エイリアスの種類のタブとグループ" {
        $cfg = Join-Path $cfgDir "config.toml"
        $orig = if (Test-Path $cfg) { Get-Content $cfg -Raw } else { "" }
        try {
            # 前のケースが残した別名(ケース4のmitsumoriなど)を除き, ここで書く別名だけにする
            $base = Remove-TomlBlocks $orig { param($b) $b.Head -in @("[alias]", "[alias_group]", "[[command]]") }
            $mine = @'
[alias]
e2eg-calc = "Calculator"
e2eg-np = "Notepad"

[alias_group]
e2eg-np = "e2eOffice"

[[command]]
name = "e2eg-web"
url = "https://example.com/?q={q}"

[[command]]
name = "e2eg-f1"
folder = 'C:\e2e-roots\v58\f1'
group = "e2e案件"

[[command]]
name = "e2eg-f2"
folder = 'C:\e2e-roots\v58\f2'
group = "e2e案件"

[[command]]
name = "e2eg-f3"
folder = 'C:\e2e-roots\v58\f3'
group = "e2e共有"

[[command]]
name = "e2eg-f4"
folder = 'C:\e2e-roots\v58\f4'
'@
            Write-ConfigWait ($base.TrimEnd() + "`n`n" + $mine + "`n")
            $w = Open-SettingsWindow
            Check "v58 設定画面が出る" ([bool]$w)
            if (-not $w) { return }
            if (-not (Open-AliasesPage $w)) { Check "v58a Aliasesの一覧を読める" $false; [E2E]::Press($VK.F4, $VK.Alt); return }
            # Allのタブは今のまま: アプリの別名(名前の順)のあとに[[command]](設定ファイルの順)
            Check "v58a 初めはAllのタブで, 全部の別名が出る" (Wait-AliasWords $w @("e2eg-calc", "e2eg-np", "e2eg-web", "e2eg-f1", "e2eg-f2", "e2eg-f3", "e2eg-f4"))
            Start-Sleep -Milliseconds 400
            Save-Screen "v58a 種類のタブ(All 7, Apps 2, Web pages 1, Folders 4など. Allは太字で下にアクセントの線. Allのタブではグループのボタンを出さない)" | Out-Null
            $tab = Find-Child $w '^(Folders|フォルダー)(\s+\d+)?$'
            Check "v58b Foldersのタブがある" ([bool]$tab)
            if (-not $tab) { [E2E]::Press($VK.F4, $VK.Alt); return }
            Write-Host ("  Foldersのタブ: " + $tab.ToString())
            Click-Child $tab
            Check "v58b Foldersのタブで一覧がフォルダーの別名だけになる" (Wait-AliasWords $w @("e2eg-f1", "e2eg-f2", "e2eg-f3", "e2eg-f4"))
            Start-Sleep -Milliseconds 400
            Save-Screen "v58b Foldersのタブ(グループのボタン All 4, e2e共有 1, e2e案件 2, No group 1. 列はWordとOpensだけ)" | Out-Null
            $chip = Find-Child $w '^e2e案件(\s+\d+)?$'
            Check "v58c グループのボタン e2e案件 がある" ([bool]$chip)
            if ($chip) {
                Click-Child $chip
                Check "v58c グループのボタンで一覧がそのグループだけになる" (Wait-AliasWords $w @("e2eg-f1", "e2eg-f2"))
                Start-Sleep -Milliseconds 400
                Save-Screen "v58c e2e案件を押した(ボタンは地の色と太字)" | Out-Null
                # 足す: 初めの種類はFolder, 初めのグループはe2e案件. グループを新しい名前に打ち替えて保存する
                $e = Open-AddAlias $w
                Check "v58d 足す窓が出る" ([bool]$e)
                if ($e) {
                    Start-Sleep -Milliseconds 400
                    Save-Screen "v58d 足す窓(種類はFolder, Groupの欄はe2e案件)" | Out-Null
                    Check "v58d 初めの種類は選んでいたタブのFolder(値の欄の名前がFolder)" ([bool](Find-Child $e '^Folder$' "Static"))
                    $cb = Get-EditorGroupBox $e
                    Write-Host ("  初めのGroupの欄: " + $(if ($cb) { $cb.Title } else { "(ComboBoxが見つからない)" }))
                    Check "v58d 初めのグループは選んでいたe2e案件" ($cb -and $cb.Title -eq "e2e案件")
                    [E2E]::Type("e2eg-new")
                    $okF = Set-EditorField $e "Folder" "C:\Windows"
                    $okG = Set-EditorGroup $e "e2e新規"
                    Start-Sleep -Milliseconds 300
                    Save-Screen "v58d Groupに新しい名前e2e新規を打った" | Out-Null
                    Check "v58d WordとFolderとGroupの欄に打てる" ($okF -and $okG)
                    Check "v58d 足す窓が閉じる" (Submit-AliasEditor $e)
                    $script:v58blk = $null
                    $saved = Wait-Until { $script:v58blk = Find-TomlBlock "[[command]]" '(?m)^\s*name\s*=\s*["'']e2eg-new["'']'; [bool]$script:v58blk } 3000
                    if ($script:v58blk) { Write-Host ("  " + ($script:v58blk.Body -replace "\r?\n", " / ")) }
                    Check "v58d フォルダーの別名が[[command]]に書かれる" ($saved -and $script:v58blk.Body -match '(?m)^\s*folder\s*=\s*["'']C:\\{1,2}Windows["'']')
                    Check "v58d [[command]]に group = e2e新規 が書かれる" ($saved -and $script:v58blk.Body -match '(?m)^\s*group\s*=\s*["'']e2e新規["'']')
                }
            }
            # Appsのタブ. タブを変えるとグループはAllに戻る(e2e案件のままならアプリの別名は出ない)
            $apps = Find-Child $w '^(Apps|アプリ)(\s+\d+)?$'
            Check "v58e Appsのタブがある" ([bool]$apps)
            if ($apps) {
                Click-Child $apps
                Check "v58e Appsのタブで一覧がアプリの別名だけになる(グループはAllに戻る)" (Wait-AliasWords $w @("e2eg-calc", "e2eg-np"))
                Start-Sleep -Milliseconds 400
                Save-Screen "v58e Appsのタブ(グループのボタン All 2, e2eOffice 1, No group 1. Allを選んだ形)" | Out-Null
                $e = Open-AddAlias $w
                Check "v58f 足す窓が出る" ([bool]$e)
                if ($e) {
                    Check "v58f 初めの種類は選んでいたタブのApp(Appの欄がある)" ([bool](Find-Child $e '^App$' "Static"))
                    [E2E]::Type("e2eg-app2")
                    $okF = Set-EditorField $e "App" "Notepad"
                    $okG = Set-EditorGroup $e "e2eアプリ"
                    Check "v58f WordとAppとGroupの欄に打てる" ($okF -and $okG)
                    Check "v58f 足す窓が閉じる" (Submit-AliasEditor $e)
                    $key = '(?m)^\s*["'']?e2eg-app2["'']?\s*=\s*'
                    Check "v58f アプリの別名は[alias]に書かれる" (Wait-Until { [bool](Find-TomlBlock "[alias]" ($key + '["'']Notepad["'']')) } 3000)
                    Check "v58f アプリの別名のグループは[alias_group]に書かれる" ([bool](Find-TomlBlock "[alias_group]" ($key + '["'']e2eアプリ["'']')))
                    Check "v58f アプリの別名は[[command]]に書かない" (-not (Find-TomlBlock "[[command]]" '(?m)^\s*name\s*=\s*["'']e2eg-app2["'']'))
                }
            }
            [E2E]::Press($VK.F4, $VK.Alt)
            Wait-Until { -not (Get-SettingsWindow) } 3000 | Out-Null
        } finally {
            Write-ConfigWait $orig
        }
        Check "v58 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # X53(T2): 設定の書き出しと読み込み. 設定画面の下の帯の Export…, Import…. --export-settings のzipの中身と, 利用者のフォルダーを %USERPROFILE% に直すこと.
    # 別名を1つ消してから --import-settings でそのzipを読むと別名が戻り, backup-… に控えができる. 拡張の .js を1つ読むと extensions に入る
    # 読み込みは設定, extensions, scripts を置き換えるので, ケースの終わりに書く前の設定に戻し, 足したファイルと控えを消す
    Invoke-Case "v59 設定の書き出しと読み込み" {
        $dir = Join-Path $env:TEMP "e2e-move"
        Remove-Item $dir -Recurse -Force -ErrorAction SilentlyContinue
        New-Item -ItemType Directory -Force -Path $dir | Out-Null
        $docs = Join-Path $env:USERPROFILE "Documents\e2e-move"
        $made = @()
        # 前からある控えは消さない(ケースの終わりに, このケースでできた控えだけを消す)
        $before = @(Get-ChildItem $cfgDir -Directory -Filter "backup-*" -ErrorAction SilentlyContinue | ForEach-Object { $_.Name })
        $orig = Set-V1Config "[[command]]`nname = `"e2emv-docs`"`nfolder = '$docs'`n"
        try {
            $w = Open-SettingsWindow
            Check "v59a 設定画面が出る" ([bool]$w)
            if ($w) {
                $script:v59b = @{}
                Wait-Until { foreach ($k in "Export…", "Import…", "Open config file") { $script:v59b[$k] = Find-Child $w ('^' + [regex]::Escape($k) + '$') "Button" }; [bool]$script:v59b["Export…"] -and [bool]$script:v59b["Import…"] } 3000 | Out-Null
                $ex = $script:v59b["Export…"]; $im = $script:v59b["Import…"]; $op = $script:v59b["Open config file"]
                Write-Host ("  下の帯: " + (@($ex, $im, $op) | ForEach-Object { if ($_) { $_.ToString() } else { "(なし)" } }) -join " / ")
                Check "v59a 下の帯に Export… と Import… がある" ($ex -and $im)
                Check "v59a 下の帯の並びは左から Export…, Import…, Open config file" ($ex -and $im -and $op -and $ex.X -lt $im.X -and $im.X -lt $op.X)
                Start-Sleep -Milliseconds 400
                Save-Screen "v59a 下の帯(Export…とImport…に矢印の絵, 縦の線, Open config file, Copy setup prompt)" | Out-Null
                [E2E]::Press($VK.F4, $VK.Alt)
                Wait-Until { -not (Get-SettingsWindow) } 3000 | Out-Null
            }
            Close-Launcher
            # 書き出すもの(拡張)と, 書き出さないもの(learn.tsv, ext-allowed.json. なければ作る)を置いておく
            Write-V1Ext "e2emove" @'
export const meta = { api: 1, title: "E2E move", keyword: "e2emove" };
export function search(q) { return [{ title: "E2E move " + q }]; }
'@
            $learn = Join-Path $cfgDir "learn.tsv"
            if (-not (Test-Path $learn)) { "# Hikidashi learn v1`n" | Set-Content -Encoding utf8NoBOM -NoNewline $learn; $made += $learn }
            if (-not (Test-Path $allowFile)) { "{}" | Set-Content -Encoding utf8NoBOM $allowFile; $made += $allowFile }
            # secrets.dat がなければ中身のない仮のファイルを作る(除外が壊れたときに zip に入って分かるように. 読めなくてもログが出るだけ)
            $secretsFile = Join-Path $cfgDir "secrets.dat"
            if (-not (Test-Path $secretsFile)) { [System.IO.File]::WriteAllBytes($secretsFile, [byte[]](1, 2, 3, 4)); $made += $secretsFile }
            Check "v59b 書き出す前に secrets.dat, learn.tsv, ext-allowed.json がある" ((Test-Path $secretsFile) -and (Test-Path $learn) -and (Test-Path $allowFile))
            Write-Host ("  書き出す前: secrets.dat " + (Test-Path $secretsFile) + ", state.txt " + (Test-Path (Join-Path $cfgDir "state.txt")))
            $zip = Join-Path $dir "e2e-settings.zip"
            $n = (Get-Log).Length
            $r = Invoke-HikidashiCli @("--export-settings", $zip)
            Check "v59b --export-settings は終了コード0" ($r.Code -eq 0)
            Check "v59b zipができる" (Wait-Until { Test-Path $zip } 5000)
            Check "v59b ログ settings: exported <zip> N files" (Wait-Until { (Get-LogSince $n) -match ('settings: exported "' + [regex]::Escape($zip) + '" \d+ files') } 5000)
            if (-not (Test-Path $zip)) { return }
            $entries = @(Get-ZipEntries $zip)
            Write-Host ("  zipの中: " + ($entries -join ", "))
            Check "v59c zipに config.toml がある" ($entries -contains "config.toml")
            Check "v59c zipに hikidashi-export.json がある" ($entries -contains "hikidashi-export.json")
            Check "v59c zipに extensions の拡張(e2emove.js)がある" (@($entries | Where-Object { $_ -match '^extensions[/\\]e2emove\.js$' }).Count -eq 1)
            Check "v59c zipに本体が書く extensions\AGENTS.md がない" (@($entries | Where-Object { $_ -match '^extensions[/\\]AGENTS\.md$' }).Count -eq 0)
            foreach ($x in "learn.tsv", "secrets.dat", "ext-allowed.json", "state.txt", "hikidashi.log") {
                Check "v59c zipに $x がない" (@($entries | Where-Object { ($_ -split '[/\\]')[-1] -eq $x }).Count -eq 0)
            }
            $meta = try { (Read-ZipText $zip "hikidashi-export.json") | ConvertFrom-Json } catch { $null }
            Check "v59c hikidashi-export.json の app は Hikidashi" ($meta -and $meta.app -eq "Hikidashi")
            $ztoml = Read-ZipText $zip "config.toml"
            $up = $env:USERPROFILE
            $upRe = '["''](' + [regex]::Escape($up) + '|' + [regex]::Escape($up.Replace('\', '\\')) + ')'
            if ($ztoml) { Write-Host ("  zipのconfig.tomlのe2emv-docs: " + ((($ztoml -split "`r?`n") | Where-Object { $_ -match 'e2e-move' }) -join " / ")) }
            Check "v59c zipのconfig.tomlで利用者のフォルダーが %USERPROFILE% になる" ($ztoml -and $ztoml -match '%USERPROFILE%(\\\\|\\)Documents(\\\\|\\)e2e-move')
            Check "v59c zipのconfig.tomlに利用者のフォルダーで始まる文字列が残らない" ($ztoml -and $ztoml -notmatch $upRe)
            # 別名を1つ消してから, zipを読み込む
            $cur = Get-Content (Join-Path $cfgDir "config.toml") -Raw
            Write-ConfigWait (Remove-TomlBlocks $cur { param($b) $b.Head -eq "[[command]]" -and $b.Body -match '(?m)^\s*name\s*=\s*["'']e2emv-docs["'']' })
            Check "v59d 読み込む前に別名を1つ消した" ((Get-Content (Join-Path $cfgDir "config.toml") -Raw) -notmatch 'e2emv-docs')
            $n = (Get-Log).Length
            $r = Invoke-HikidashiCli @("--import-settings", $zip)
            Check "v59d --import-settings(zip)は終了コード0" ($r.Code -eq 0)
            Check "v59d ログ settings: imported <zip> replace" (Wait-Until { (Get-LogSince $n) -match ('settings: imported "' + [regex]::Escape($zip) + '" replace') } 5000)
            Check "v59d 消した別名が設定ファイルに戻る" (Wait-Until { (Get-Content (Join-Path $cfgDir "config.toml") -Raw -ErrorAction SilentlyContinue) -match '(?m)^\s*name\s*=\s*["'']e2emv-docs["'']' } 5000)
            Wait-LogQuiet 3000 500
            $newBk = @(Get-ChildItem $cfgDir -Directory -Filter "backup-*" -ErrorAction SilentlyContinue | Where-Object { $before -notcontains $_.Name })
            Write-Host ("  できた控え: " + (($newBk | ForEach-Object { $_.Name }) -join ", "))
            $bk = $newBk | Where-Object { $_.Name -match '^backup-\d{8}-\d{6}$' } | Select-Object -First 1
            Check "v59d backup-YYYYMMDD-HHMMSS のフォルダーができる" ([bool]$bk)
            $bkCfg = if ($bk) { Join-Path $bk.FullName "config.toml" } else { "" }
            Check "v59d 控えに読み込む前の config.toml(消した別名がない)がある" ($bk -and (Test-Path $bkCfg) -and ((Get-Content $bkCfg -Raw) -notmatch 'e2emv-docs'))
            Check "v59d zipにあった拡張(e2emove.js)は extensions に残る" (Test-Path (Join-Path $extDir "e2emove.js"))
            if (Open-Launcher) {
                $l = Search-Text "e2emv-docs"
                Check "v59d 読み込んだ設定の別名が引き出しに出る(1行目が e2emv-docs)" ($l -match 'top "e2emv-docs"')
            } else { Check "v59d 窓が開く" $false }
            Close-Launcher
            # 拡張の .js を1つ読み込む
            $js = Join-Path $dir "e2emvimp.js"
            @'
export const meta = { api: 1, title: "E2E move import", keyword: "e2emvimp" };
export function search(q) { return [{ title: "E2E move import " + q }]; }
'@ | Set-Content -Encoding utf8NoBOM $js
            $n = (Get-Log).Length
            $r = Invoke-HikidashiCli @("--import-settings", $js)
            Check "v59e --import-settings(.js)は終了コード0" ($r.Code -eq 0)
            Check "v59e 拡張が extensions に入る" (Wait-Until { Test-Path (Join-Path $extDir "e2emvimp.js") } 5000)
            Check "v59e ログ settings: imported <.js> extension" (Wait-Until { (Get-LogSince $n) -match ('settings: imported "' + [regex]::Escape($js) + '" extension') } 5000)
        } finally {
            foreach ($x in "e2emove", "e2emvimp") { Remove-Item (Join-Path $extDir "$x.js") -Force -ErrorAction SilentlyContinue }
            foreach ($b in @(Get-ChildItem $cfgDir -Directory -Filter "backup-*" -ErrorAction SilentlyContinue | Where-Object { $before -notcontains $_.Name })) { Remove-Item $b.FullName -Recurse -Force -ErrorAction SilentlyContinue }
            foreach ($f in $made) { Remove-Item $f -Force -ErrorAction SilentlyContinue }
            Remove-Item $dir -Recurse -Force -ErrorAction SilentlyContinue
            Write-ConfigWait $orig
        }
        Check "v59 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # X51(T3): 拡張の窓の部品(uses: ["windows"]). 許可を聞く. 操作の戻り値 { arrange } で, 開いていたメモ帳を動かし, 閉じていれば開いて置く.
    # { data } で extensions\data\<名前>.json に保存し, 次の ctx.data() で同じ値を読む
    # メモ帳のexeは, 保存するデータに ctx.windows() の値を入れておき, 閉じてから開くときに使う(なければPowerShellで見たパス)
    Invoke-Case "v60 拡張から窓を置く, データを保存する" {
        $dir = Join-Path $env:TEMP "e2e-win"
        New-Item -ItemType Directory -Force -Path $dir | Out-Null
        $txt = Join-Path $dir "e2ewin.txt"
        "e2ewin" | Set-Content $txt
        $dataFile = Join-Path $extDir "data\e2ewin.json"
        $orig = Set-V1Config ""
        try {
            Remove-Item $dataFile -Force -ErrorAction SilentlyContinue
            Remove-V1Allowed "e2ewin"
            Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force
            Start-Process notepad.exe $txt
            $up = Wait-Until { [bool](Get-NotepadWindow "*e2ewin*") } 10000
            Check "v60 メモ帳が開く" $up
            if (-not $up) { return }
            $npPath = (Get-Process notepad -ErrorAction SilentlyContinue | Select-Object -First 1).Path
            if (-not $npPath) { $npPath = "C:\Windows\System32\notepad.exe" }
            Write-Host "  メモ帳のexe: $npPath"
            $js = @'
export const meta = { api: 1, title: "E2E windows", keyword: "e2ewin", uses: ["windows"] };
const NOTEPAD = NPPATH;
function notepad(ctx) { return ctx.windows().find(w => /\\notepad\.exe$/i.test(w.exe || "")); }
export function search(q, ctx) {
  const d = ctx.data();
  return [{ title: "data " + (d ? d.n + "-" + d.s : "none"), subtitle: "windows " + ctx.windows().length,
    actions: [{ title: "Save data", run: "save" }, { title: "Move notepad", run: "move" }, { title: "Open notepad", run: "open" }] }];
}
export function save(row, ctx) { const w = notepad(ctx); return { data: { n: 42, s: "abc", exe: w ? w.exe : null } }; }
export function move(row, ctx) {
  const w = notepad(ctx);
  if (!w) return { message: "no notepad window" };
  return { arrange: [{ exe: w.exe, x: 100, y: 100, w: 600, h: 400 }] };
}
export function open(row, ctx) {
  const d = ctx.data();
  return { arrange: [{ exe: (d && d.exe) || NOTEPAD, open: true, x: 100, y: 100, w: 600, h: 400 }] };
}
'@
            Write-V1Ext "e2ewin" ($js.Replace("NPPATH", ($npPath | ConvertTo-Json))) -NoAllow
            # 許可を聞く(ウィンドウのタイトルを読むので)
            if (Open-Launcher) {
                Clear-Input
                $n = (Get-Log).Length
                [E2E]::Type("e2ewin x")
                Check "v60a uses: windows の拡張は許可を聞く" (Wait-Until { (Get-LogSince $n) -match 'ext: ask allow e2ewin' } 5000)
                Start-Sleep -Milliseconds 400
                Save-Screen "v60a 許可の箱(Reads the windows that are open (app, title, position), and opens and moves them)" | Out-Null
                [E2E]::Press($VK.Enter)
                Check "v60a 許可した" (Wait-Until { (Get-LogSince $n) -match 'ext: allowed e2ewin ' } 3000)
            } else { Check "v60a 窓が開く" $false }
            Close-Launcher
            # { data } の保存と ctx.data()
            $n = (Get-Log).Length
            if (Invoke-RowAction "e2ewin x" "Save data") {
                Check "v60b { data } を返す操作が動く" (Wait-Until { (Get-LogSince $n) -match 'ext: action "e2ewin" "Save data" ok' } 5000)
                Check "v60b extensions\data\e2ewin.json ができる" (Wait-Until { Test-Path $dataFile } 5000)
                $raw = if (Test-Path $dataFile) { Get-Content $dataFile -Raw } else { "" }
                Write-Host "  e2ewin.json: $($raw.Trim())"
                $d = try { $raw | ConvertFrom-Json } catch { $null }
                Check "v60b 返した値(n 42, s abc)が保存される" ($d -and $d.n -eq 42 -and $d.s -ceq "abc")
            } else { Check "v60b メニューに Save data がある" $false }
            Close-Launcher
            if (Open-Launcher) {
                $l = Search-Text "e2ewin y"
                Check "v60b 次の ctx.data() で同じ値を読む(1行目が data 42-abc)" ($l -match 'top "data 42-abc"')
            } else { Check "v60b 窓が開く" $false }
            Close-Launcher
            # { arrange }: 開いていたメモ帳を動かす. 動いたと分かるよう, 先に別の位置へ動かしておく
            $np = Get-NotepadWindow "*e2ewin*"
            if ($np) { [E2E]::Move($np.Handle, 320, 260, 480, 300) | Out-Null }
            $n = (Get-Log).Length
            if ($np -and (Invoke-RowAction "e2ewin x" "Move notepad")) {
                Check "v60c ログ windows: arrange done 1/1" (Wait-Until { (Get-LogSince $n) -match 'windows: arrange done 1/1 \d+ms' } 10000)
                $l = Get-LogSince $n
                Write-Host ("  " + ((($l -split "`n") | Where-Object { $_ -match "windows: |ext: action" } | ForEach-Object { $_.Trim() }) -join " / "))
                Check "v60c ログ windows: arrange start 1" ($l -match 'windows: arrange start 1\s')
                Check "v60c ログ windows: placed notepad.exe moved" ($l -match 'windows: placed "notepad\.exe" moved \d+ms')
                $r = [E2E]::Rect($np.Handle)
                Write-Host ("  メモ帳: " + ($r -join ","))
                Check "v60c 開いていたメモ帳が x=100, y=100, w=600, h=400 になる(GetWindowRect)" (Test-Rect $r @(100, 100, 600, 400))
                Close-Launcher
                Start-Sleep -Milliseconds 300
                Save-Screen "v60c メモ帳を100,100 600x400に置いた" | Out-Null
            } else { Check "v60c メモ帳があり, メニューに Move notepad がある" $false }
            Close-Launcher
            # 閉じてから動かす(open: true): メモ帳が開いてその位置になる
            Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force
            Wait-Until { -not (Get-NotepadWindow) } 5000 | Out-Null
            $n = (Get-Log).Length
            if (Invoke-RowAction "e2ewin x" "Open notepad") {
                Check "v60d ログ windows: arrange done 1/1" (Wait-Until { (Get-LogSince $n) -match 'windows: arrange done 1/1 \d+ms' } 30000)
                $l = Get-LogSince $n
                Write-Host ("  " + ((($l -split "`n") | Where-Object { $_ -match "windows: |ext: action" } | ForEach-Object { $_.Trim() }) -join " / "))
                Check "v60d ログ windows: placed notepad.exe opened" ($l -match 'windows: placed "notepad\.exe" opened \d+ms')
                Check "v60d メモ帳が開く" (Wait-Until { $script:v60np = Get-NotepadWindow; [bool]$script:v60np } 5000)
                $r = if ($script:v60np) { [E2E]::Rect($script:v60np.Handle) } else { $null }
                Write-Host ("  メモ帳: " + ($r -join ","))
                Check "v60d 開いたメモ帳が x=100, y=100, w=600, h=400 になる(GetWindowRect)" (Test-Rect $r @(100, 100, 600, 400))
                Close-Launcher
                Start-Sleep -Milliseconds 300
                Save-Screen "v60d 閉じていたメモ帳を開いて置いた" | Out-Null
            } else { Check "v60d メニューに Open notepad がある" $false }
            Close-Launcher
        } finally {
            Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force
            Remove-Item (Join-Path $extDir "e2ewin.js"), $dataFile -Force -ErrorAction SilentlyContinue
            $dd = Join-Path $extDir "data"
            if ((Test-Path $dd) -and -not (Get-ChildItem $dd -Force)) { Remove-Item $dd -Force -ErrorAction SilentlyContinue }
            Remove-V1Allowed "e2ewin"
            Remove-Item $dir -Recurse -Force -ErrorAction SilentlyContinue
            Write-ConfigWait $orig
        }
        Check "v60 落ちない" (-not $script:E2EProc.HasExited)
    } { & $script:reset; Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force }

    # X51, X52(T4): 同梱の拡張 ws(ワークスペース). メモ帳で索引に入るファイルを, エクスプローラーでフォルダーを開いておき, ws e2e朝 でEnterすると
    # extensions\data\workspace.json に2つの窓(documentがそのファイルとフォルダー)を書く. 両方を閉じ, ws の一覧で e2e朝 を選んでEnterすると, 同じものを開いて保存した位置に置く
    Invoke-Case "v61 ワークスペースの保存と再現" {
        $wsBase = Join-Path $v1base "e2ews"
        $memo = Join-Path $wsBase "e2ews-memo.txt"
        $wsDir = Join-Path $wsBase "e2ews-dir"
        $wsFile = Join-Path $extDir "data\workspace.json"
        $shellBefore = @(Get-ShellWindows | ForEach-Object { [long]$_.HWND })
        New-Item -ItemType Directory -Force -Path $wsDir | Out-Null
        "e2e ws" | Set-Content $memo
        # 探すフォルダーに$v1baseを足す(メモ帳のタイトルのファイル名から, 引き出しの索引でパスを引くため)
        $orig = Set-V1Config ""
        try {
            Remove-Item $wsFile -Force -ErrorAction SilentlyContinue
            # 保存するのは出ている窓の全部なので, 前のケースのメモ帳とフォルダーの窓を閉じておく
            Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force
            Close-ShellWindows
            Start-Process notepad.exe $memo
            Start-Process explorer.exe $wsDir
            $okN = Wait-Until { [bool](Get-NotepadWindow "*e2ews-memo*") } 10000
            $okE = Wait-Until { @(Get-ShellWindows "*e2ews-dir*").Count -gt 0 } 10000
            Check "v61 メモ帳とエクスプローラーが開く" ($okN -and $okE)
            if (-not ($okN -and $okE)) { return }
            # 保存した位置に戻ったと分かるよう, 決めた位置に置いておく
            $npw = Get-NotepadWindow "*e2ews-memo*"
            $exh = [IntPtr][long]@(Get-ShellWindows "*e2ews-dir*")[0].HWND
            [E2E]::Move($npw.Handle, 60, 70, 520, 360) | Out-Null
            [E2E]::Move($exh, 420, 180, 560, 420) | Out-Null
            Wait-Until { (Test-Rect ([E2E]::Rect($npw.Handle)) @(60, 70, 520, 360) 0) -and (Test-Rect ([E2E]::Rect($exh)) @(420, 180, 560, 420) 0) } 3000 | Out-Null
            $npRect = [E2E]::Rect($npw.Handle); $exRect = [E2E]::Rect($exh)
            Write-Host ("  保存する前: メモ帳 " + ($npRect -join ",") + " / エクスプローラー " + ($exRect -join ","))
            # 保存: ws e2e朝 の1行目(保存の行)でEnter
            $saved = $false
            if (Open-Launcher) {
                $n0 = (Get-Log).Length
                Search-Text "ws e2e朝" 3000 | Out-Null
                # 拡張の結果は検索の行より後に届くので, 1行目が保存の行になるのを待つ(Enterで選んだ行はログの search: enter で見る)
                Wait-Until { (Get-LogSince $n0) -match 'search: "ws e2e朝" .*top "Save current layout as “e2e朝”"' } 3000 | Out-Null
                Start-Sleep -Milliseconds 300
                Save-Screen "v61a 保存の行(2行目は窓の数, 画面の数, アプリの名前)" | Out-Null
                $n1 = (Get-Log).Length
                [E2E]::Press($VK.Enter)
                Check 'v61a ws e2e朝 の1行目は Save current layout as “e2e朝”' (Wait-Until { (Get-LogSince $n1) -match 'search: enter "ws e2e朝" picked #1\s+"Save current layout as “e2e朝”"' } 3000)
                $saved = Wait-Until { (Test-Path $wsFile) -and ((Get-Content $wsFile -Raw -ErrorAction SilentlyContinue) -match 'e2e朝') } 10000
                Check "v61a extensions\data\workspace.json に保存する" $saved
                Start-Sleep -Milliseconds 300
                Save-Screen "v61a 保存したあと(下の帯 Saved e2e朝 · 2 windows)" | Out-Null
            } else { Check "v61a 窓が開く" $false }
            Close-Launcher
            $ws = try { Get-Content $wsFile -Raw -ErrorAction Stop | ConvertFrom-Json } catch { $null }
            $e = if ($ws) { @($ws.workspaces) | Where-Object { $_.name -eq "e2e朝" } | Select-Object -First 1 } else { $null }
            $wins = if ($e) { @($e.windows) } else { @() }
            Write-Host ("  保存した窓: " + (($wins | ForEach-Object { "$($_.exe) | $($_.app) | $($_.document) | $($_.x),$($_.y) $($_.w)x$($_.h) $($_.state)" }) -join " / "))
            # 保存するのは出ている窓の全部(Actionsのマシンでは, ほかにWindows Terminalなどの窓も出ている)
            Check "v61a 保存した窓にメモ帳とエクスプローラーがある" (@($wins | Where-Object { "$($_.exe)" -match '(notepad|explorer)\.exe$' }).Count -ge 2)
            $wn = $wins | Where-Object { "$($_.exe)" -match 'notepad\.exe$' } | Select-Object -First 1
            $we = $wins | Where-Object { "$($_.exe)" -match 'explorer\.exe$' } | Select-Object -First 1
            # X64: 開いていたファイル, フォルダー, ページは覚えない
            Check "v61a メモ帳の窓はファイルを覚えない" ($wn -and -not "$($wn.document)")
            Check "v61a エクスプローラーの窓はフォルダーを覚えない" ($we -and -not "$($we.document)")
            # 再現で開くのをメモ帳とエクスプローラーの2つにするため, 保存したデータからほかの窓を外す(ほかの窓はActionsのマシンにあるもの)
            if ($e -and $wins.Count -gt 2) {
                $e.windows = @($wn, $we)
                $ws | ConvertTo-Json -Depth 10 | Set-Content -Encoding utf8NoBOM $wsFile
                Write-Host "  保存したデータから, メモ帳とエクスプローラーのほかの窓を外した"
            }
            # 両方を閉じてから, ws の一覧で e2e朝 を選んでEnter
            Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force
            Close-ShellWindows "*e2ews-dir*"
            Wait-Until { -not (Get-NotepadWindow "*e2ews-memo*") -and @(Get-ShellWindows "*e2ews-dir*").Count -eq 0 } 5000 | Out-Null
            if ($saved -and (Open-Launcher)) {
                $l = Search-Text "ws " 3000
                Check "v61b ws の一覧の1行目は e2e朝" ($l -match 'top "e2e朝"')
                Start-Sleep -Milliseconds 400
                Save-Screen "v61b wsの一覧(1行目 e2e朝, 2行目 2 windows · 1 display · saved 月日, 右端 workspace, 右の欄にアプリとdocumentの名前)" | Out-Null
                $n = (Get-Log).Length
                [E2E]::Press($VK.Enter)
                $done = Wait-Until { (Get-LogSince $n) -match 'windows: arrange done \d+/\d+ \d+ms' } 60000
                $l = Get-LogSince $n
                Write-Host ("  " + ((($l -split "`n") | Where-Object { $_ -match "windows: " } | ForEach-Object { $_.Trim() }) -join " / "))
                Check "v61b ログ windows: arrange done 2/2" ($done -and $l -match 'windows: arrange done 2/2 \d+ms')
                # X64: アプリだけを起動する. メモ帳はファイルなし, エクスプローラーはフォルダーなしで開く
                Check "v61b メモ帳を起動して置く" ($l -match 'windows: placed "notepad\.exe" opened')
                Check "v61b エクスプローラーを起動して置く" ($l -match 'windows: placed "explorer\.exe" (opened|moved)')
                Check "v61b メモ帳はファイルを開かない" (-not (Get-NotepadWindow "*e2ews-memo*"))
                Check "v61b エクスプローラーは保存したフォルダーを開かない" (@(Get-ShellWindows "*e2ews-dir*").Count -eq 0)
                $np = Get-NotepadWindow "*"
                $r1 = if ($np) { [E2E]::Rect($np.Handle) } else { $null }
                Write-Host ("  再現したあと: メモ帳 " + ($r1 -join ","))
                Check "v61b メモ帳が保存した位置に開く(±8px)" (Test-Rect $r1 $npRect)
                Close-Launcher
                Start-Sleep -Milliseconds 300
                Save-Screen "v61b 再現したあと" | Out-Null
            } elseif ($saved) { Check "v61b 窓が開く" $false }
            Close-Launcher
            # X64: 前の版で保存したファイル(document)が残っていても使わない. .htmlをメモ帳で開いていたデータでも, メモ帳だけを起動する
            if ($saved -and $wn) {
                $page = Join-Path $wsBase "e2ews-page.html"
                "<p>e2e ws</p>" | Set-Content $page
                Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force
                Close-ShellWindows "*e2ews-dir*"
                Wait-Until { -not (Get-NotepadWindow) } 5000 | Out-Null
                $ws = Get-Content $wsFile -Raw | ConvertFrom-Json
                $e = @($ws.workspaces) | Where-Object { $_.name -eq "e2e朝" } | Select-Object -First 1
                $wh = @($e.windows) | Where-Object { "$($_.exe)" -match 'notepad\.exe$' } | Select-Object -First 1
                # 前の版で保存したデータを作る(今の版は document を書かない)
                $wh | Add-Member -NotePropertyName document -NotePropertyValue $page -Force
                $e.windows = @($wh)
                $ws | ConvertTo-Json -Depth 10 | Set-Content -Encoding utf8NoBOM $wsFile
                if (Open-Launcher) {
                    $l = Search-Text "ws " 3000
                    $n = (Get-Log).Length
                    [E2E]::Press($VK.Enter)
                    $done = Wait-Until { (Get-LogSince $n) -match 'windows: arrange done \d+/\d+ \d+ms' } 60000
                    $l = Get-LogSince $n
                    Write-Host ("  " + ((($l -split "`n") | Where-Object { $_ -match "windows: " } | ForEach-Object { $_.Trim() }) -join " / "))
                    Check "v61c 前の版のdocumentは使わない" ($l -notmatch 'e2ews-page\.html')
                    Check "v61c ログ windows: arrange done 1/1" ($done -and $l -match 'windows: arrange done 1/1 \d+ms')
                    Start-Sleep -Milliseconds 1500
                    Check "v61c メモ帳は.htmlを開かない" (-not (Get-NotepadWindow "*e2ews-page*"))
                    Close-Launcher
                    Start-Sleep -Milliseconds 300
                    Save-Screen "v61c メモ帳だけを起動した" | Out-Null
                } else { Check "v61c 窓が開く" $false }
                Close-Launcher
            }
        } finally {
            Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force
            Close-ShellWindows "*" $shellBefore
            Remove-Item $wsFile -Force -ErrorAction SilentlyContinue
            $dd = Join-Path $extDir "data"
            if ((Test-Path $dd) -and -not (Get-ChildItem $dd -Force)) { Remove-Item $dd -Force -ErrorAction SilentlyContinue }
            Remove-Item $wsBase -Recurse -Force -ErrorAction SilentlyContinue
            Write-ConfigWait $orig
        }
        Check "v61 落ちない" (-not $script:E2EProc.HasExited)
    } { & $script:reset; Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force }

    # ---- X68(拡張がファイルを読む. meta.files と ctx.readText)で使う道具 ----
    # 試しのCSVとフォルダーは C:\e2e-roots の下に置く(%TEMP% は 8.3 の短い名前になり, ファイルを選ぶ画面が返すパスと字が変わるため)
    $filesBase = "C:\e2e-roots\v62files"
    $sjisCsv = Join-Path $filesBase "parts-sjis.csv"
    $pickDir = "C:\e2e-roots\v63files"
    $utf8Csv = Join-Path $pickDir "parts-utf8.csv"
    $dotsDir = "C:\e2e-roots\v64dots"
    # 読めた一覧の控え(試し版でない本体は %LOCALAPPDATA%\Hikidashi\ext-lists\<名前>.json)
    $extLists = Join-Path $env:LOCALAPPDATA "Hikidashi\ext-lists"
    function Remove-V1ExtList([string]$Name) { Remove-Item (Join-Path $extLists "$Name.json") -Force -ErrorAction SilentlyContinue }
    # CSVの1行目を飛ばし, 2列目を題, 1列目を2行目にした行を返す拡張. FILES は meta.files の中身
    $filesJs = @'
export const meta = { api: 1, title: "TITLE", keyword: "KEY", itemsRefresh: "open", files: { FILES } };
export function items(ctx) {
  const lines = ctx.readText("parts").split(/\r?\n/).slice(1).filter(l => l.trim());
  return lines.map(l => {
    const c = l.split(",");
    return { id: c[0], title: c[1], subtitle: c[0], words: [c[0], c[2]].filter(Boolean), kind: "text", value: c[0] };
  });
}
'@
    function Get-FilesJs([string]$Title, [string]$Key, [string]$Files) { $filesJs.Replace("TITLE", $Title).Replace("KEY", $Key).Replace("FILES", $Files) }
    # 打った一覧の後ろに字を足し(一覧は読み直さずに絞る), 検索のログの最後の行を返す
    function Add-ListQuery([string]$Full, [string]$Tail, [int]$Ms = 3000) {
        $m = (Get-Log).Length
        [E2E]::Press(0x23)  # End
        [E2E]::Type($Tail)
        Wait-Search $Full $m $Ms
        $last = Get-LastSearch $m
        Write-Host "  $Full -> $last"
        return $last
    }
    # ファイルを選ぶ画面(IFileOpenDialog. 窓の種類 #32770)を表題で探す
    function Get-FileDialog([string]$Title) { Get-AppWindows | Where-Object { $_.ClassName -eq "#32770" -and $_.Title -eq $Title } | Select-Object -First 1 }

    # X68(T3): パスを書いた拡張は初めて使うときに許可を聞き, Enterで許可するとShift_JISのCSVを読んで一覧にする
    Invoke-Case "v62 拡張がパスを書いたファイルを読む" {
        $orig = Set-V1Config ""
        foreach ($x in "e2efiles", "e2epick", "e2edots") { Remove-V1Allowed $x; Remove-V1ExtList $x }
        New-Item -ItemType Directory -Force -Path $filesBase | Out-Null
        [IO.File]::WriteAllText($sjisCsv, "品番,品名,よみ`r`nR-0603-102,チップ抵抗 1kΩ 0603,ていこう`r`n", [Text.Encoding]::GetEncoding(932))
        $files = 'parts: { kind: "file", label: "Parts table", path: "' + $sjisCsv.Replace('\', '\\') + '" }'
        Write-V1Ext "e2efiles" (Get-FilesJs "E2E files" "pn" $files) -NoAllow
        if (Open-Launcher) {
            Clear-Input; [E2E]::Press($VK.Back); Start-Sleep -Milliseconds 200
            $n = (Get-Log).Length
            [E2E]::Type("pn ")
            $asked = Wait-Until { (Get-LogSince $n) -match 'ext: ask allow e2efiles' } 5000
            Check "v62a 許可を聞く(ext: ask allow e2efiles)" $asked
            if ($asked) {
                Start-Sleep -Milliseconds 400
                Check "v62a 許可の前は読まない" ((Get-LogSince $n) -notmatch 'ext: read e2efiles\.')
                Save-Screen "v62a Allow E2E files? と箱の Reads Parts table: <パス>, 最後の行 read other files" | Out-Null
                [E2E]::Press($VK.Enter)
                Check "v62b 許可したログの終わりに files=1" (Wait-Until { (Get-LogSince $n) -match '(?m)ext: allowed e2efiles net=0 clipboard=no(?: [^\r\n]*)? files=1\r?$' } 3000)
                Check "v62b Shift_JISのCSVを cp932 で読む" (Wait-Until { (Get-LogSince $n) -match 'ext: read e2efiles\.parts \d+ bytes cp932 \d+ms' } 8000)
                Check "v62b 一覧ができる" (Wait-Until { (Get-LogSince $n) -match 'ext: items e2efiles \d+ rows in \d+ ms' } 8000)
                Check "v62b ext-allowed.json に書く" ((Test-Path $allowFile) -and ((Get-Content $allowFile -Raw) -match '"e2efiles"'))
                Start-Sleep -Milliseconds 400
                Save-Screen "v62b 一覧と下の帯 Allowed E2E files" | Out-Null
                $last = Add-ListQuery "pn R-0603" "R-0603"
                Check "v62c pn R-0603 で チップ抵抗 1kΩ 0603 の行が出る" ($last -match 'top "チップ抵抗 1kΩ 0603"')
                Start-Sleep -Milliseconds 300
                Save-Screen "v62c pn R-0603" | Out-Null
            }
        } else { Check "v62a 窓が開く" $false }
        Close-Launcher
        # 拡張とCSVと許可は v64 が使うので残す(v64 の終わりに片付ける)
        Restore-Config $orig
        Start-Sleep -Milliseconds 1000
        Check "v62 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # X68(T3): パスのない拡張は Choose the file for <label> の行を出し, Enterでファイルを選ぶ画面を開く. 選んだUTF-8のCSVを読んで一覧にする
    Invoke-Case "v63 拡張が読むファイルを選ぶ" {
        $orig = Set-V1Config ""
        Remove-V1Allowed "e2epick"; Remove-V1ExtList "e2epick"
        New-Item -ItemType Directory -Force -Path $pickDir | Out-Null
        [IO.File]::WriteAllText($utf8Csv, "品番,品名,よみ`r`nC-1005-104,セラミックコンデンサ 0.1uF 1005,こんでんさ`r`n", (New-Object System.Text.UTF8Encoding $false))
        Write-V1Ext "e2epick" (Get-FilesJs "E2E pick" "pk" 'parts: { kind: "file", label: "Parts table" }') -NoAllow
        $dlgTitle = "Choose the file for Parts table (E2E pick)"
        try {
            if (Open-Launcher) {
                Clear-Input; [E2E]::Press($VK.Back); Start-Sleep -Milliseconds 200
                $n = (Get-Log).Length
                [E2E]::Type("pk ")
                $asked = Wait-Until { (Get-LogSince $n) -match 'ext: ask choose e2epick\.parts' } 5000
                Check "v63a ファイルを選ぶ行を出す(ext: ask choose e2epick.parts)" $asked
                if (-not $asked) { return }
                Start-Sleep -Milliseconds 400
                Save-Screen "v63a Choose the file for Parts table の行と下の帯 Enter Choose…  Esc Cancel" | Out-Null
                [E2E]::Press($VK.Enter)
                $dlg = $null
                $opened = Wait-Until { $script:v63dlg = Get-FileDialog $dlgTitle; [bool]$script:v63dlg } 8000
                $dlg = $script:v63dlg
                if (-not $opened) { Write-Host ("  窓: " + ((Get-AppWindows | ForEach-Object { $_.ClassName + " '" + $_.Title + "'" }) -join " / ")) }
                Check "v63b Enterでファイルを選ぶ画面が開く(表題 $dlgTitle)" $opened
                if (-not $opened) { return }
                $filter = [E2E]::ChildByText($dlg.Handle, "ComboBox", @("CSV, TSV, text (*.csv;*.tsv;*.txt)"))
                Check "v63b 種類は CSV, TSV, text (*.csv;*.tsv;*.txt)" ($filter -ne [IntPtr]::Zero)
                Start-Sleep -Milliseconds 400
                Save-Screen "v63b ファイルを選ぶ画面" | Out-Null
                # ファイル名の欄(Alt+N)にパスを入れ, 入ったのを確かめてから開く
                [E2E]::Focus($dlg.Handle) | Out-Null
                Wait-Until { [bool](Get-AppWindows | Where-Object { $_.Handle -eq $dlg.Handle -and $_.Foreground }) } 3000 | Out-Null
                [E2E]::Press($VK.N, $VK.Alt)
                [E2E]::Press($VK.A, $VK.Ctrl)
                [E2E]::Type($utf8Csv)
                $typed = Wait-Until { [E2E]::ChildByText($dlg.Handle, "Edit", @($utf8Csv)) -ne [IntPtr]::Zero } 3000
                Check "v63c ファイル名の欄にパスが入る" $typed
                if (-not $typed) { return }
                $m = (Get-Log).Length
                [E2E]::Press($VK.Enter)
                Check "v63c ファイルを選ぶ画面が閉じる" (Wait-Until { -not (Get-FileDialog $dlgTitle) } 5000)
                Check "v63c 選んだログ(ext: files e2epick chose parts <パス>)" (Wait-Until { (Get-LogSince $m) -match ('ext: files e2epick chose parts ' + [regex]::Escape($utf8Csv)) } 5000)
                Check "v63c UTF-8のCSVを utf-8 で読む" (Wait-Until { (Get-LogSince $m) -match 'ext: read e2epick\.parts \d+ bytes utf-8 \d+ms' } 8000)
                Check "v63c 一覧ができる" (Wait-Until { (Get-LogSince $m) -match 'ext: items e2epick \d+ rows in \d+ ms' } 8000)
                $shown = Wait-Until { [bool](Get-Launcher) } 3000
                Check "v63c 選んだあともランチャーが開いている" $shown
                if (-not $shown) { return }
                [E2E]::Focus((Get-Launcher).Handle) | Out-Null
                Start-Sleep -Milliseconds 400
                Save-Screen "v63c 一覧と下の帯 Allowed E2E pick: reads Parts table(緑)" | Out-Null
                $last = Add-ListQuery "pk C-1005" "C-1005"
                Check "v63d 選んだファイルの行が一覧に出る" ($last -match 'top "セラミックコンデンサ 0\.1uF 1005"')
            } else { Check "v63a 窓が開く" $false }
        } finally {
            Close-Launcher
            Remove-Item (Join-Path $extDir "e2epick.js") -Force -ErrorAction SilentlyContinue
            Remove-V1Allowed "e2epick"; Remove-V1ExtList "e2epick"
            Remove-Item $pickDir -Recurse -Force -ErrorAction SilentlyContinue
            Restore-Config $orig
        }
        Start-Sleep -Milliseconds 1000
        Check "v63 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # X68(T3): v62 のあとでCSVを消すと, 読めない理由をログに出し, 前に読めた一覧で探せる. .. を含む相対パスは読む前に断る
    Invoke-Case "v64 読めないファイルと前の一覧, .. を含むパス" {
        $orig = Set-V1Config ""
        try {
            $ready = (Test-Path (Join-Path $extDir "e2efiles.js")) -and (Test-Path $sjisCsv) -and (Test-Path $allowFile) -and ((Get-Content $allowFile -Raw) -match '"e2efiles"')
            Check "v64 v62 の拡張, CSV, 許可が残っている(v62 と続けて回す)" $ready
            if (-not $ready) { return }
            Remove-Item $sjisCsv -Force
            if (Open-Launcher) {
                $n = Enter-Fresh "pn "
                Check "v64a ファイルがないログ(failed: can't find parts-sjis.csv)" (Wait-Until { (Get-LogSince $n) -match [regex]::Escape("ext: read e2efiles.parts failed: can't find parts-sjis.csv") } 8000)
                Check "v64a 前の一覧を使うログ" (Wait-Until { (Get-LogSince $n) -match 'ext: items e2efiles using the saved list from \d{4}-\d{2}-\d{2} \d{2}:\d{2} \(\d+ rows\)' } 8000)
                Start-Sleep -Milliseconds 400
                Save-Screen "v64a 下の帯の右に赤い字 Can't find parts-sjis.csv · showing the list from … · choose it again in Settings" | Out-Null
                $last = Add-ListQuery "pn R-0603" "R-0603"
                Check "v64a pn R-0603 で前の行(チップ抵抗 1kΩ 0603)が出る" ($last -match 'top "チップ抵抗 1kΩ 0603"')
                Close-Launcher
            } else { Check "v64a 窓が開く" $false }
            # .. を含む相対パスを読む拡張(フォルダーの場所). フォルダーの外にファイルを置き, 読めてしまえば分かるようにする
            New-Item -ItemType Directory -Force -Path $dotsDir | Out-Null
            "secret" | Set-Content -Encoding utf8NoBOM "C:\e2e-roots\v64secret.txt"
            $dotsJs = @'
export const meta = { api: 1, title: "E2E dots", keyword: "pd", itemsRefresh: "open", files: { parts: { kind: "folder", label: "Parts folder", path: "DIR" } } };
export function items(ctx) {
  return [{ title: "Dots " + ctx.readText("parts", "../v64secret.txt").trim() }];
}
'@
            Write-V1Ext "e2edots" ($dotsJs.Replace("DIR", $dotsDir.Replace('\', '\\'))) -NoAllow
            if (Open-Launcher) {
                Clear-Input; [E2E]::Press($VK.Back); Start-Sleep -Milliseconds 200
                $n = (Get-Log).Length
                [E2E]::Type("pd ")
                $asked = Wait-Until { (Get-LogSince $n) -match 'ext: ask allow e2edots' } 5000
                Check "v64b 許可を聞く(ext: ask allow e2edots)" $asked
                if ($asked) {
                    Start-Sleep -Milliseconds 400
                    Save-Screen "v64b Allow E2E dots? と箱の Reads files in Parts folder: <パス>" | Out-Null
                    [E2E]::Press($VK.Enter)
                    Check "v64b .. を含むパスは読めないログ(ext: read e2edots.parts failed: …)" (Wait-Until { (Get-LogSince $n) -match 'ext: read e2edots\.parts failed: ' } 8000)
                    Check "v64b フォルダーの外のファイルは読まない" ((Get-LogSince $n) -notmatch 'ext: read e2edots\.parts \d+ bytes')
                    Start-Sleep -Milliseconds 400
                    Save-Screen "v64b .. を含むパスを読んだとき" | Out-Null
                }
            } else { Check "v64b 窓が開く" $false }
            Close-Launcher
        } finally {
            Close-Launcher
            foreach ($x in "e2efiles", "e2edots") {
                Remove-Item (Join-Path $extDir "$x.js") -Force -ErrorAction SilentlyContinue
                Remove-V1Allowed $x; Remove-V1ExtList $x
            }
            Remove-Item $filesBase, $dotsDir -Recurse -Force -ErrorAction SilentlyContinue
            Remove-Item "C:\e2e-roots\v64secret.txt" -Force -ErrorAction SilentlyContinue
            Restore-Config $orig
        }
        Start-Sleep -Milliseconds 1000
        Check "v64 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # K77: 検索の入力欄に画像を貼ると書く窓. 書く窓はほかの窓が前に出ても閉じず, Escで閉じ, 出し直すと文と画像を全部選んだ形
    Invoke-Case "8 書く窓はEscまで閉じない" {
        $opened = Open-Launcher
        Check "8a 窓が開く" $opened
        if (-not $opened) { return }
        Clear-Input
        Type-Wait "what is this" 300
        $n = (Get-Log).Length
        [E2E]::Press($VK.Enter, $VK.Shift)
        $composed = Wait-Until { (Get-LogSince $n) -match [regex]::Escape("compose: shown (12 chars)") } 3000
        Write-Host ("  " + ((((Get-LogSince $n) -split "`n") | Where-Object { $_ -match "compose:" }) -join " / "))
        Check "8a Shift+Enterで書く窓になる" $composed
        if (-not $composed) { return }
        # K121: 書く窓を出しただけでは, ChatGPTのブラウザーを起動しない(先読みはやめた)
        Start-Sleep -Milliseconds 500
        Check "8a 書く窓を出してもChatGPTのブラウザーを起動しない" (-not ((Get-LogSince $n) -match "chatgpt: (started|opened)"))
        Start-Sleep -Milliseconds 500
        Save-Screen "8a Shift+Enterで書く窓(文を引き継ぐ)" | Out-Null
        # ほかの窓(メモ帳)を前に出しても, 書く窓は見えたまま
        $np = Start-Process notepad -PassThru
        Check "8b メモ帳が前に出る" (Wait-Until { -not (Get-Launcher).Foreground } 5000)
        Start-Sleep -Milliseconds 1000
        Check "8b ほかの窓が前に出ても書く窓は閉じない" ([bool](Get-Launcher))
        Save-Screen "8b メモ帳が前(書く窓は一番手前のまま)" | Out-Null
        # 前にないときのホットキーは, 隠さずに前に出す
        [E2E]::Press($VK.F12, $VK.Ctrl)
        Check "8c ホットキーで書く窓が前に出る" (Wait-Until { $l = Get-Launcher; $l -and $l.Foreground } 3000)
        Get-Process -Id $np.Id -ErrorAction SilentlyContinue | Stop-Process -Force
        Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force
        if (-not (Get-Launcher)) { return }
        [E2E]::Press($VK.Esc)
        Check "8d Escで書く窓が閉じる" (Wait-Until { -not (Get-Launcher) } 3000)
        # K103(R1): 出し直すと検索. 書きかけは残り, Shift+Enterで開く
        $n = (Get-Log).Length
        $opened = Open-Launcher
        Check "8e 出し直せる" $opened
        if (-not $opened) { return }
        Check "8e 検索で出る(書きかけは残る)" (Wait-Until { (Get-LogSince $n) -match "compose: draft kept, showing search" } 3000)
        Start-Sleep -Milliseconds 600
        Save-Screen "8e 出し直した(検索. 書きかけは残る)" | Out-Null
        $n = (Get-Log).Length
        [E2E]::Press($VK.Enter, $VK.Shift)
        Check "8f Shift+Enterで書きかけを開く" (Wait-Until { (Get-LogSince $n) -match "compose: opened the draft \(\d+ chars\)" } 3000)
        Write-Host ("  " + ((((Get-LogSince $n) -split "`n") | Where-Object { $_ -match "compose:" }) -join " / "))
        Start-Sleep -Milliseconds 500
        Save-Screen "8f Shift+Enterで開いた(文だけ)" | Out-Null
        [E2E]::Press($VK.Esc)
        Wait-Until { -not (Get-Launcher) } 3000 | Out-Null
        $n = (Get-Log).Length
        $opened = Open-Launcher
        if (-not $opened) { Check "8g 出し直せる" $false; return }
        Start-Sleep -Milliseconds 500
        Type-Wait "kaigi" 800
        Save-Screen "8g 出し直して打った(検索の一覧)" | Out-Null
        Check "8g 打っても書く窓を開かない" (-not ((Get-LogSince $n) -match "compose: opened the draft"))
        Clear-Input
        $n = (Get-Log).Length
        [E2E]::Type("c ")
        Check "8h c だけで書きかけを開く" (Wait-Until { (Get-LogSince $n) -match "compose: opened the draft \(\d+ chars\)" } 3000)
        Start-Sleep -Milliseconds 400
        Save-Screen "8h c で開いた" | Out-Null
        Check "8 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # K121: Enterで, ChatGPT専用のプロフィールのブラウザー(Chrome)を起動し, 操作の窓口で質問を入れる(auto_send = falseなので送らない).
    # ウィンドウは出すが前には出さない. 開いたままの次の質問は新しいウィンドウ. そのあとHikidashiで開いたブックマークは, ふだんのChromeに出る
    Invoke-Case "6 ChatGPT専用のブラウザーに質問を入れる" {
        Start-WarmChrome
        Set-E2EBookmark "chrome"
        $orig = Merge-Config @("browser|browser = `"chrome`"", "browser|open_in = `"tab`"")
        $opened = Open-Launcher
        Check "6 窓が開く" $opened
        if (-not $opened) { Restore-Config $orig; return }
        Clear-Input
        $n = (Get-Log).Length
        [E2E]::Type("c ")
        Wait-Until { (Get-LogSince $n) -match "compose: (shown|opened the draft)" } 3000 | Out-Null
        [E2E]::Type("e2e test")
        Start-Sleep -Milliseconds 300
        Check "6a 書いている間はブラウザーを起動しない" (-not ((Get-LogSince $n) -match "chatgpt: (started|opened)"))
        # ケース8の書きかけが残っていると`c `で書きかけが開き, 次の行に打った8文字が付く(改行も1文字に数える)
        $draft = [regex]::Match((Get-LogSince $n), "compose: opened the draft \((\d+) chars\)")
        $want = 8 + $(if ($draft.Success) { [int]$draft.Groups[1].Value + 1 } else { 0 })
        $n = (Get-Log).Length
        [E2E]::Press($VK.Enter)
        Check "6a Enterでウィンドウが隠れる" (Wait-Until { -not (Get-Launcher) } 3000)
        Wait-Until { (Get-LogSince $n) -match $gptEnd } 60000 | Out-Null
        $l = Get-LogSince $n
        Show-GptLog $l
        $m = [regex]::Match($l, "chatgpt: started the ChatGPT browser \(Chrome, port (\d+)\)")
        Check "6a 専用のブラウザーを起動する" $m.Success
        $port = $m.Groups[1].Value
        Check "6a 入力欄に入ったのを確かめる($want 文字)" ($l -match [regex]::Escape("chatgpt: the input box has the question ($want chars)"))
        Check "6a auto_send = falseなら入れるだけ" ($l -match [regex]::Escape("chatgpt: put the question only (auto_send is off)"))
        Check "6a 送らない" (-not ($l -match "chatgpt: sent by"))
        $gw = @(Get-GptWindows)
        Write-Host ("  ChatGPTのウィンドウ: " + (($gw | ForEach-Object { "$($_.Title) fg=$($_.Foreground) $($_.X),$($_.Y)" }) -join " / "))
        Check "6b ChatGPTのウィンドウが出る" ($gw.Count -gt 0)
        Check "6b 前には出さない" (@($gw | Where-Object { $_.Foreground }).Count -eq 0)
        Check "6b 実行した画面で最大化する(K124)" (($l -match "chatgpt: maximized the window on the display") -and (Wait-Until { Test-Maximized (Get-GptWindows | Select-Object -First 1) } 5000))
        Check "6b 専用のプロフィールで動く" ((Get-DedicatedPids).Count -gt 0)
        Save-Screen "6b 専用のブラウザーに質問が入った" | Out-Null
        # 6c ChatGPTのウィンドウが開いているときの次の質問は, 新しいウィンドウ(K121の2)
        $opened = Open-Launcher
        if (-not $opened) { Check "6c 窓が開く" $false; Restore-Config $orig; return }
        Clear-Input
        $q = "zzqq e2e second question"
        [E2E]::Type($q)
        Start-Sleep -Milliseconds 1000
        $n = (Get-Log).Length
        [E2E]::Press($VK.Enter)
        Wait-Until { (Get-LogSince $n) -match $gptEnd } 60000 | Out-Null
        $l = Get-LogSince $n
        Show-GptLog $l
        Check "6c 動いている専用のブラウザーに新しいウィンドウを開く" ($l -match "chatgpt: opened a new window in the ChatGPT browser \(Chrome, port $port\)")
        Check "6c 入力欄に入ったのを確かめる" ($l -match [regex]::Escape("chatgpt: the input box has the question ($($q.Length) chars)"))
        Check "6c ChatGPTのウィンドウが2つになる" (Wait-Until { @(Get-GptWindows).Count -ge 2 } 5000)
        Check "6c 新しいウィンドウも最大化する" (($l -match "chatgpt: maximized the window on the display") -and (Wait-Until { @(Get-GptWindows | Where-Object { Test-Maximized $_ }).Count -ge 2 } 5000))
        Check "6c 前には出さない" (@(Get-GptWindows | Where-Object { $_.Foreground }).Count -eq 0)
        # 6d そのあとHikidashiで開いたブックマークは, ふだんのChromeに出る
        Test-BookmarkBesideChatGpt "6d" $port
        Restore-Config $orig
        Check "6 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # K121: 既定のブラウザーがEdgeの人. ふだんのEdgeが動いていないときにChatGPTに聞き, そのあと新しいウィンドウで開くブックマークがふだんのEdgeに出る
    Invoke-Case "23 Edgeの専用のブラウザーとブックマーク" {
        Get-Process msedge -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
        Start-Sleep -Seconds 2
        Set-E2EBookmark "edge"
        $orig = Merge-Config @("browser|browser = `"edge`"", "browser|open_in = `"window`"")
        $opened = Open-Launcher
        Check "23 窓が開く" $opened
        if (-not $opened) { Restore-Config $orig; return }
        Clear-Input
        $q = "zzqq e2e edge question"
        [E2E]::Type($q)
        Start-Sleep -Milliseconds 1000
        $n = (Get-Log).Length
        [E2E]::Press($VK.Enter)
        Wait-Until { (Get-LogSince $n) -match $gptEnd } 60000 | Out-Null
        $l = Get-LogSince $n
        Show-GptLog $l
        $m = [regex]::Match($l, "chatgpt: started the ChatGPT browser \(Edge, port (\d+)\)")
        Check "23a Edgeの専用のブラウザーを起動する" $m.Success
        Check "23a 入力欄に入ったのを確かめる" ($l -match [regex]::Escape("chatgpt: the input box has the question ($($q.Length) chars)"))
        Check "23a 最大化する" (($l -match "chatgpt: maximized the window on the display") -and (Wait-Until { Test-Maximized (Get-GptWindows | Select-Object -First 1) } 5000))
        Save-Screen "23a Edgeの専用のブラウザーに質問が入った" | Out-Null
        Test-BookmarkBesideChatGpt "23b" $m.Groups[1].Value
        Restore-Config $orig
        Check "23 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # K111: MIPIの計算. ビット列はSSCの10から. 読み解いた行のEnterは内容の文, →のメニューでビット列. 値から作った帯の行のEnterはビット列.
    # 帯の色(欄ごと)と案内の行の強調は画像で見る
    Invoke-Case "24 MIPIのコピーと→のメニュー" {
        $bits = "1001100101110010011100000"
        $text = "Register Write · SA 0x6 · Addr 0x1C · Data 0x38"
        $clip = { $c = Get-Clipboard -Raw; if ($c) { $c.TrimEnd() } else { "" } }
        # 24a 読み解いてEnter: 内容の文
        Set-Clipboard -Value "e2e"
        $opened = Open-Launcher
        Check "24a 窓が開く" $opened
        if (-not $opened) { return }
        Clear-Input
        Type-Wait "mipi 10 0110 010 11100 1 00111000 0 0" 1200
        Save-Screen "24a 読み解いた帯とまとめ" | Out-Null
        [E2E]::Press($VK.Enter)
        $ok = Wait-Until { (& $clip) -eq $text } 3000
        Check "24a Enterで内容の文をコピー" $ok
        if (-not $ok) { Write-Host ("  クリップボード: " + (& $clip)) }
        # 24b →のメニューの2番目(Copy bits)
        Set-Clipboard -Value "e2e"
        $opened = Open-Launcher
        Check "24b 窓が開く" $opened
        if (-not $opened) { return }
        Clear-Input
        Type-Wait "mipi 10 0110 010 11100 1 00111000 0 0" 1200
        [E2E]::Press($VK.Right)
        Start-Sleep -Milliseconds 600
        Save-Screen "24b →のメニュー" | Out-Null
        [E2E]::Press($VK.Down)
        Start-Sleep -Milliseconds 200
        [E2E]::Press($VK.Enter)
        $ok = Wait-Until { (& $clip) -eq $bits } 3000
        Check "24b メニューのCopy bitsでビット列をコピー" $ok
        if (-not $ok) { Write-Host ("  クリップボード: " + (& $clip)) }
        # 24c 案内の行(画像で見る)
        $opened = Open-Launcher
        Check "24c 窓が開く" $opened
        if (-not $opened) { return }
        Clear-Input
        Type-Wait "mipi 6 er " 1000
        Save-Screen "24c 案内の行(BCを強調)" | Out-Null
        # 24d 値から作ってEnter: ビット列
        Set-Clipboard -Value "e2e"
        Clear-Input
        Type-Wait "mipi 6 w 1C 38" 1200
        Save-Screen "24d 作った帯" | Out-Null
        [E2E]::Press($VK.Enter)
        $ok = Wait-Until { (& $clip) -eq $bits } 3000
        Check "24d 作った帯の行のEnterでビット列をコピー" $ok
        if (-not $ok) { Write-Host ("  クリップボード: " + (& $clip)) }
        Check "24 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # K114: 見つからない根(手元とつながらない共有フォルダー)があっても, ほかの根の索引はできる. あとで見つかれば作る.
    # sync.dbはあるがBoxのフォルダーがない(サインインしていない)ときは, bxでBox Drive was not found
    Invoke-Case "25 見つからない根とBoxのフォルダー" {
        $base = "C:\e2e-roots\k114"
        $present = Join-Path $base "present"; $missing = Join-Path $base "missing"
        $unc = "\\192.0.2.1\e2e-share"
        Remove-Item -Recurse -Force $base -ErrorAction SilentlyContinue
        New-Item -ItemType Directory -Force -Path $present | Out-Null
        "x" | Set-Content (Join-Path $present "k114-present.txt")
        $cfg = Join-Path $cfgDir "config.toml"
        $orig = if (Test-Path $cfg) { Get-Content $cfg -Raw } else { "" }
        $n = (Get-Log).Length
        $line = "roots = ['%USERPROFILE%', '$unc', '$missing', '$present']"
        $text = if ($orig -match '(?m)^\s*roots\s*=') { [regex]::Replace($orig, '(?m)^\s*roots\s*=.*$', $line.Replace('$', '$$')) } else { $orig.TrimEnd() + "`n[files]`n$line`n" }
        $text = $text.TrimEnd() + "`n[debug]`nsearch_log = true`n"
        $text | Set-Content -Encoding utf8NoBOM -NoNewline $cfg
        $ep = [regex]::Escape("user index: ${present}:")
        $em = [regex]::Escape("user index: ${missing}: not found (looks again when opened after 5 min)")
        $t0 = Get-Date
        $got = Wait-Until { $l = Get-LogSince $n; ($l -match $ep) -and ($l -match $em) } 15000
        Write-Host ("  " + [int]((Get-Date) - $t0).TotalMilliseconds + " ms: " + (((Get-LogSince $n) -split "`r?`n" | Where-Object { $_ -match "user index|stuck|done after" }) -join " / "))
        Check "25a ある根の索引ができ, ない根はnot found" $got
        # 設定の[files]が変わったときだけ作り直すので, 根の並びを変えて保存する
        $withRoots = { param($r) [regex]::Replace($text, '(?m)^\s*roots\s*=.*$', ("roots = [" + (($r | ForEach-Object { "'$_'" }) -join ", ") + "]").Replace('$', '$$')) }
        # 25b 見つからなかった根を作って設定を保存し直すと, 索引ができる(続けて書くと設定の読み直しが1回にまとまるので, 1.5秒あける)
        Start-Sleep -Milliseconds 1500
        New-Item -ItemType Directory -Force -Path $missing | Out-Null
        "x" | Set-Content (Join-Path $missing "k114-later.txt")
        $n = (Get-Log).Length
        (& $withRoots @('%USERPROFILE%', $unc, $present, $missing)) | Set-Content -Encoding utf8NoBOM -NoNewline $cfg
        $got = Wait-Until { (Get-LogSince $n) -match ([regex]::Escape("user index: ${missing}:") + " \d+ entries") } 15000
        Check "25b あとで作った根の索引ができる" $got
        $opened = Open-Launcher
        if ($opened) {
            Clear-Input
            $n = (Get-Log).Length
            Type-Wait "k114-later" 1200
            Check "25b あとで作った根のファイルが出る" ((Get-LogSince $n) -match 'search: "k114-later"[^\r\n]*top "k114-later\.txt"')
            Save-Screen "25b k114-later" | Out-Null
            [E2E]::Press($VK.Esc)
            Wait-Until { -not (Get-Launcher) } 3000 | Out-Null
        }
        # 25c sync.dbはあるがBoxのフォルダーが空(オフラインで起動したときのBox Driveと同じ. K116). 本物のBox Driveがあるときは試さない
        $boxData = Join-Path $env:LOCALAPPDATA "Box\Box\data"
        if (Test-Path $boxData) {
            Write-Host "  Box Driveのデータがあるので25cは試さない"
        } else {
            New-Item -ItemType Directory -Force -Path $boxData | Out-Null
            "" | Set-Content (Join-Path $boxData "sync.db")
            New-Item -ItemType Directory -Force -Path (Join-Path $base "nobox") | Out-Null
            (Join-Path $base "nobox") | Set-Content (Join-Path $boxData "sync_root_folder.txt")
            $n = (Get-Log).Length
            (& $withRoots @('%USERPROFILE%', $present, $missing, $unc)) | Set-Content -Encoding utf8NoBOM -NoNewline $cfg
            $got = Wait-Until { (Get-LogSince $n) -match "box drive: Box folder not found" } 15000
            Check "25c Boxのフォルダーが空だとログに書く" $got
            $opened = Open-Launcher
            if ($opened) {
                Clear-Input
                $n = (Get-Log).Length
                Type-Wait "bx " 1200
                Save-Screen "25c bx (Boxのフォルダーが空)" | Out-Null
                Check "25c bx の1行目はBox Drive was not found" ((Get-LogSince $n) -match 'mode box rows 1 [^\r\n]*top "Box Drive was not found"')
                # 25d Boxのフォルダーに中身ができたあと(サインインしたとき), bx を打つと確かめ直す(前の確認から10秒あける. K115, K116).
                # sync.dbは空なので読めず, could notの行が出れば確かめ直したと分かる
                New-Item -ItemType Directory -Force -Path (Join-Path $base "nobox\All Files") | Out-Null
                Start-Sleep -Seconds 11
                $n = (Get-Log).Length
                [E2E]::Type("a")
                $got = Wait-Until { (Get-LogSince $n) -match "box drive: could not read" } 6000
                Write-Host ("  " + (((Get-LogSince $n) -split "`r?`n" | Where-Object { $_ -match "box drive|stuck" }) -join " / "))
                Check "25d bx を打つとBoxのフォルダーを確かめ直す" $got
                [E2E]::Press($VK.Esc)
                Wait-Until { -not (Get-Launcher) } 3000 | Out-Null
            }
            Remove-Item -Recurse -Force (Join-Path $env:LOCALAPPDATA "Box") -ErrorAction SilentlyContinue
        }
        Restore-Config $orig
        Start-Sleep -Milliseconds 1500
        Remove-Item -Recurse -Force $base -ErrorAction SilentlyContinue
        Check "25 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # K119: 左ボタンを押したまま動かすとウィンドウが動く(入力欄でも行でも). 離したあとも続けて打てる. 動かさずに押せば今どおり. 出し直すと元の位置
    Invoke-Case "26 ウィンドウを動かす" {
        $opened = Open-Launcher
        Check "26 窓が開く" $opened
        if (-not $opened) { return }
        Clear-Input
        [E2E]::Type("= ")
        Start-Sleep -Milliseconds 300
        [E2E]::Type("12.5*")
        Start-Sleep -Milliseconds 600
        $w0 = Get-Launcher
        $near = { param($w, $x, $y) $w -and [Math]::Abs($w.X - $x) -le 3 -and [Math]::Abs($w.Y - $y) -le 3 }
        # 26a 入力欄の文字の右を押したまま右下へ動かす
        $n = (Get-Log).Length
        [E2E]::Drag($w0.X + 450, $w0.Y + 30, $w0.X + 450 + 150, $w0.Y + 30 + 120)
        Start-Sleep -Milliseconds 300
        $w1 = Get-Launcher
        Write-Host ("  before ($($w0.X), $($w0.Y)) after ($($w1.X), $($w1.Y)) / " + (((Get-LogSince $n) -split "`r?`n" | Where-Object { $_ -match "move:" }) -join " / "))
        Check "26a 入力欄を押したまま動かすとウィンドウが動く" (& $near $w1 ($w0.X + 150) ($w0.Y + 120))
        Check "26a ログにmove:" ((Get-LogSince $n) -match "move: the window moved to")
        # 26b 離したあと, クリックし直さずに続きを打てる
        [E2E]::Type("3.8")
        Start-Sleep -Milliseconds 800
        Save-Screen "26b 動かしてから3.8を打った" | Out-Null
        # 26c 動かさずに入力欄を押しても, ウィンドウは動かない
        [E2E]::Click($w1.X + 450, $w1.Y + 30, $false)
        Start-Sleep -Milliseconds 300
        Check "26c 動かさずに押すと動かない" (& $near (Get-Launcher) $w1.X $w1.Y)
        # 26d 答えの行を押したまま左へ動かすと, 開かずに(隠れずに)ウィンドウが動く
        Set-Clipboard -Value "e2e"
        [E2E]::Drag($w1.X + 300, $w1.Y + 92, $w1.X + 300 - 100, $w1.Y + 92)
        Start-Sleep -Milliseconds 400
        $w2 = Get-Launcher
        Check "26d 行を押したまま動かすとウィンドウが動く" (& $near $w2 ($w1.X - 100) $w1.Y)
        Check "26d 行は開かない(コピーしない)" ((Get-Clipboard -Raw) -notmatch "47\.5")
        # 26e Enterで答えをコピーする(打った12.5*3.8が入っている)
        [E2E]::Press($VK.Enter)
        Check "26e 続けて打った式の答えがコピーされる" (Wait-Until { (Get-Clipboard -Raw) -match "^47\.5" } 3000)
        if (Get-Launcher) { [E2E]::Press($VK.Esc); Wait-Until { -not (Get-Launcher) } 3000 | Out-Null }
        # 26f 出し直すと元の位置(動かした位置は覚えない)
        $opened = Open-Launcher
        Start-Sleep -Milliseconds 300
        Check "26f 出し直すと元の位置" ($opened -and (& $near (Get-Launcher) $w0.X $w0.Y))
        [E2E]::Press($VK.Esc)
        Wait-Until { -not (Get-Launcher) } 3000 | Out-Null
        Check "26 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # K122: Hikidashiを出しているときのAlt+Sで設定画面, Alt+Mでマニュアル. 窓は隠れる. 書く窓でも同じ
    Invoke-Case "28 Alt+SとAlt+M" {
        $settingsWin = { Get-AppWindows | Where-Object { $_.Width -ge 500 -and $_.Height -ge 400 } | Select-Object -First 1 }
        $opened = Open-Launcher
        Check "28 窓が開く" $opened
        if (-not $opened) { return }
        Clear-Input
        $n = (Get-Log).Length
        [E2E]::Press(0x53, $VK.Alt)
        Check "28a Alt+Sで設定画面が出る" (Wait-Until { [bool](& $settingsWin) } 6000)
        Check "28a ランチャーは隠れる" (-not (Get-Launcher))
        Check "28a ログ" ((Get-LogSince $n) -match "key: Alt\+S opens the settings")
        Save-Screen "28a Alt+Sで設定画面" | Out-Null
        [E2E]::Press($VK.F4, $VK.Alt)
        Wait-Until { -not (& $settingsWin) } 3000 | Out-Null
        # 書く窓でも
        $opened = Open-Launcher
        if (-not $opened) { Check "28b 窓が開く" $false; return }
        Clear-Input
        [E2E]::Type("c ")
        Start-Sleep -Milliseconds 500
        $n = (Get-Log).Length
        [E2E]::Press(0x4D, $VK.Alt)
        Check "28b 書く窓でAlt+Mでマニュアルを開く" (Wait-Until { (Get-LogSince $n) -match "key: Alt\+M opens the manual" } 3000)
        Check "28b ランチャーは隠れる" (Wait-Until { -not (Get-Launcher) } 3000)
        Start-Sleep -Seconds 2
        Save-Screen "28b Alt+Mでマニュアル" | Out-Null
        Check "28 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # K123: 日本語入力で変換中の文字が, 日本語入力の白い小窓でなく入力欄の中に描かれるか(日本語入力をActionsのマシンに入れて試す)
    Invoke-Case "29 日本語入力の変換中の文字" {
        $t0 = Get-Date
        $cap = Get-WindowsCapability -Online -Name "Language.Basic~~~ja-JP~0.0.1.0" -ErrorAction SilentlyContinue
        Write-Host "  ja-JPの基本: $($cap.State)"
        if ($cap -and $cap.State -ne "Installed") {
            try { Add-WindowsCapability -Online -Name "Language.Basic~~~ja-JP~0.0.1.0" -ErrorAction Stop | Out-Null } catch { Write-Host "  入れられない: $_" }
        }
        Write-Host ("  入れるのに " + [int]((Get-Date) - $t0).TotalSeconds + " 秒")
        # 使う人の言語の一覧に日本語(Microsoft IME)を足す(入れただけでは切り替えられない)
        try { $ll = New-WinUserLanguageList en-US; $ll.Add("ja-JP"); Set-WinUserLanguageList $ll -Force; Write-Host ("  言語: " + ((Get-WinUserLanguageList | ForEach-Object { $_.LanguageTag + "[" + ($_.InputMethodTips -join ",") + "]" }) -join " ")) } catch { Write-Host "  言語の一覧: $_" }
        if (-not ("ImeProbe" -as [type])) {
            Add-Type -TypeDefinition @"
using System; using System.Runtime.InteropServices;
public static class ImeProbe {
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern IntPtr LoadKeyboardLayout(string id, uint flags);
}
"@
        }
        $orig = Merge-Config @("debug|search_log = true", "ui|theme = `"dark`"")
        $hkl = [ImeProbe]::LoadKeyboardLayout("00000411", 1)
        Write-Host "  日本語のキー配列: $hkl"
        $opened = Open-Launcher
        Check "29 窓が開く" $opened
        if (-not $opened) { return }
        Clear-Input
        # 前に出ている窓(Hikidashi)の入力言語を日本語にし, 日本語入力をオンにする(VK_IME_ON)
        [ImeProbe]::PostMessage([ImeProbe]::GetForegroundWindow(), 0x50, [IntPtr]::Zero, $hkl) | Out-Null
        Start-Sleep -Milliseconds 800
        $kl = (Get-Process -Id $script:E2EProc.Id | Out-Null)
        [E2E]::Press(0x16)
        Start-Sleep -Milliseconds 300
        Save-Screen "29 日本語入力に切り替えた" | Out-Null
        [E2E]::Press(0x16)
        Start-Sleep -Milliseconds 500
        $n = (Get-Log).Length
        foreach ($k in "KAIGI".ToCharArray()) { [E2E]::Press([byte][char]$k); Start-Sleep -Milliseconds 120 }
        Start-Sleep -Milliseconds 800
        Save-Screen "29a かいぎを打った(変換中)" | Out-Null
        Start-Sleep -Milliseconds 600
        Save-Screen "29a かいぎを打った(変換中. 0.6秒後)" | Out-Null
        $l = Get-LogSince $n
        Write-Host ("  " + (($l -split "`r?`n" | Where-Object { $_ -match "ime:" }) -join " / "))
        Check "29a 変換の知らせが入力欄に届く" ($l -match "ime: (start composition|composition)")
        [E2E]::Press($VK.Space)
        Start-Sleep -Milliseconds 800
        Save-Screen "29b Spaceで変換(候補)" | Out-Null
        [E2E]::Press($VK.Enter)
        Start-Sleep -Milliseconds 1200
        Save-Screen "29c Enterで確定" | Out-Null
        $l = Get-LogSince $n
        Write-Host ("  " + (($l -split "`r?`n" | Where-Object { $_ -match "ime:|search:" } | Select-Object -Last 4) -join " / "))
        Check "29c 確定した文字で探す" ($l -match 'search: "[^"]*[一-龥ぁ-んァ-ン]')
        [E2E]::Press(0x1A)
        [E2E]::Press($VK.Esc)
        Restore-Config $orig
        Check "29 落ちない" (-not $script:E2EProc.HasExited)
    } $reset

    # ---- v1の11章の9(試し版の置き場と同時起動, 初回に写す. X8)で使う道具 ----
    # 試し版のexe: workflowが版を1.0.0-e2eに書き換えたビルドを別のフォルダーに作り, E2E_PREVIEW_EXEで場所を渡す
    $pvExe = if ($env:E2E_PREVIEW_EXE) { $env:E2E_PREVIEW_EXE } else { Join-Path (Split-Path $Exe) "preview\Hikidashi.exe" }
    $pvExe = if (Test-Path $pvExe) { (Resolve-Path $pvExe).Path } else { "" }
    $mainExe = (Resolve-Path $Exe).Path
    $pvDir = Join-Path $env:APPDATA "Hikidashi-v1"
    $pvLocal = Join-Path $env:LOCALAPPDATA "Hikidashi-v1"
    $pvLog = Join-Path $pvDir "hikidashi.log"
    # T2のケースで%APPDATA%\Hikidashiを控えておく場所
    $pvBak = Join-Path $env:TEMP "e2e-hikidashi-appdata-backup"
    function Get-PvLog { if (Test-Path $pvLog) { Get-Content $pvLog -Raw } else { "" } }
    function Get-PvLogSince([int]$n) { $l = Get-PvLog; if ($l.Length -gt $n) { $l.Substring($n) } else { "" } }
    function Show-PvLog([string]$l) { Write-Host ("  試し版のログ: " + ((($l -split "`r?`n") | Where-Object { $_ -match "preview:|taking over|hotkey \d|config error" } | ForEach-Object { $_.Trim() }) -join " / ")) }
    # 試し版のプロセス(置いた場所のexeで見分ける. v0.2系と同じHikidashiの名前なので)
    function Get-PvProcs { @(Get-Process Hikidashi -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $pvExe }) }
    # 試し版を終わらせる. 窓に終わりの知らせ(WM_APP_QUIT. 別の場所のexeが前のものを終わらせるときと同じ)を送り, 終わらなければ止める.
    # 返す値: none(動いていない), quit(知らせで終わった), killed(止めた)
    function Stop-Preview {
        $procs = Get-PvProcs
        if ($procs.Count -eq 0) { return "none" }
        $posted = $false
        foreach ($p in $procs) { if ([E2E]::Post([E2E]::FindTop("Hikidashi-v1Window", $p.Id), 0x8003)) { $posted = $true } }
        if ($posted -and (Wait-Until { (Get-PvProcs).Count -eq 0 } 10000)) { return "quit" }
        Get-PvProcs | Stop-Process -Force -ErrorAction SilentlyContinue
        Wait-Until { (Get-PvProcs).Count -eq 0 } 5000 | Out-Null
        return "killed"
    }
    # 試し版のデータを消し, 初めての起動の質問を出さないようstate.txtだけを書く(既存のケースがv0.2系にしているのと同じ形).
    # ホットキーはv0.2系(Ctrl+F12)と別のCtrl+F11
    function Reset-PvData {
        Stop-Preview | Out-Null
        Remove-Item $pvDir -Recurse -Force -ErrorAction SilentlyContinue
        Remove-Item $pvLocal -Recurse -Force -ErrorAction SilentlyContinue
        New-Item -ItemType Directory -Force -Path $pvDir | Out-Null
        "hotkey = Ctrl+F11`nautostart_asked = true`n" | Set-Content -Encoding utf8NoBOM (Join-Path $pvDir "state.txt")
    }
    function Start-Preview([string[]]$Arguments = @()) {
        $p = @{ FilePath = $pvExe; PassThru = $true }
        if ($Arguments.Count -gt 0) { $p.ArgumentList = $Arguments }
        Start-Process @p
    }
    # v0.2系(ふつうのビルド)が動いているようにする. 止まっていれば起動し直す(前のケースや試し版が終わらせていたとき)
    function Ensure-MainApp {
        if ($script:E2EProc -and -not $script:E2EProc.HasExited) { return }
        $m = (Get-Log).Length
        Start-App $Exe -ReadyWhen { (Get-LogSince $m) -match "hotkey 1 registered" } | Out-Null
    }
    # 試し版のランチャーの窓を出す($script:E2EProcを試し版にしてから呼ぶ. ホットキーはCtrl+F11)
    function Open-PvLauncher {
        if (Get-Launcher) { [E2E]::Press($VK.Esc); Wait-Until { -not (Get-Launcher) } 3000 | Out-Null }
        for ($i = 0; $i -lt 3; $i++) {
            [E2E]::Press($VK.F11, $VK.Ctrl)
            if (Wait-Until { [bool](Get-Launcher) } 3000) { return $true }
        }
        return $false
    }
    # その窓の入力欄(子の窓のEdit)の中身. 窓がなければ$null
    function Get-InputText([IntPtr]$Window) { if ($Window -eq [IntPtr]::Zero) { $null } else { [E2E]::Text([E2E]::Child($Window, "Edit")) } }
    function Get-FileHashOrNull([string]$Path) { try { (Get-FileHash $Path -ErrorAction Stop).Hash } catch { $null } }
    # フォルダーの中のファイルの一覧(相対パス. 並べたもの)
    function Get-FileList([string]$Dir) { if (Test-Path $Dir) { (@(Get-ChildItem $Dir -Recurse -File -Force | ForEach-Object { $_.FullName.Substring($Dir.Length) }) | Sort-Object) -join "|" } else { "" } }

    # X8(v1の11章の9. T1): 試し版(版に-が付く)は名前をHikidashi-v1に分け, v0.2系と同時に動く.
    # --queryは自分と同じ版の窓(試し版はHikidashi-v1Window, v0.2系はHikidashiWindow)にだけ渡す. 試し版を終わらせてもv0.2系は動いたまま
    Invoke-Case "v54 試し版とv0.2系を同時に動かす" {
        if (-not $pvExe) { Check "v54 試し版のexeがある(E2E_PREVIEW_EXE)" $false; return }
        Reset-PvData
        Ensure-MainApp
        $main = $script:E2EProc
        # v0.2系の窓を出し, 入力欄を空にしておく
        $opened = Open-Launcher
        Check "v54a v0.2系の窓が開く" $opened
        if (-not $opened) { return }
        Clear-Input
        $pv = Start-Preview
        $ready = Wait-Until { (Get-PvLog) -match "hotkey 1 registered" } 20000
        Show-PvLog (Get-PvLog)
        Check "v54a 試し版の準備ができる(試し版のログにhotkey 1 registered)" $ready
        $running = "(?m)^\d+ " + [regex]::Escape("preview: running as Hikidashi-v1 (version 1.0.0-e2e)") + "\r?$"
        Check "v54a 試し版のログに preview: running as Hikidashi-v1 (version 1.0.0-e2e)" (Wait-Until { (Get-PvLog) -match $running } 5000)
        # 起きないことを見るので, 少し待ってから見る
        Start-Sleep -Milliseconds 1500
        Check "v54a 試し版のプロセスが残る" (-not $pv.HasExited)
        Check "v54a v0.2系のプロセスが残る" (-not $main.HasExited)
        Check "v54a v0.2系のログには preview: running as の行が出ない" (-not ((Get-E2EFullLog) -match [regex]::Escape("preview: running as")))
        Save-Screen "v54a 試し版を起動した" | Out-Null
        if ($pv.HasExited -or $main.HasExited) { return }

        # v54b 試し版のexeに--query: 試し版の入力欄に入り, v0.2系の入力欄は変わらない
        $pvWin = [E2E]::FindTop("Hikidashi-v1Window", $pv.Id)
        $mainWin = [E2E]::FindTop("HikidashiWindow", $main.Id)
        Check "v54b 試し版の窓のクラスはHikidashi-v1Window" ($pvWin -ne [IntPtr]::Zero)
        Check "v54b v0.2系の窓のクラスはHikidashiWindow" ($mainWin -ne [IntPtr]::Zero)
        if ($pvWin -eq [IntPtr]::Zero -or $mainWin -eq [IntPtr]::Zero) { return }
        $mainBefore = Get-InputText $mainWin
        $s = Start-Preview @("--query", "preview-q")
        Wait-Until { $s.HasExited } 10000 | Out-Null
        $got = Wait-Until { (Get-InputText $pvWin) -ceq "preview-q" } 5000
        Write-Host ("  試し版の入力欄: '" + (Get-InputText $pvWin) + "' / v0.2系の入力欄: '" + (Get-InputText $mainWin) + "'")
        Check "v54b 試し版の入力欄に preview-q が入る" $got
        Check "v54b 試し版の窓(Hikidashi-v1Window)が出る" (Wait-Until { @([E2E]::Windows($pv.Id) | Where-Object { $_.ClassName -eq "Hikidashi-v1Window" }).Count -gt 0 } 3000)
        Check "v54b v0.2系の入力欄は変わらない" ((Get-InputText $mainWin) -ceq $mainBefore)
        Save-Screen "v54b 試し版に--query preview-q" | Out-Null

        # v54c v0.2系のexeに--query: その逆
        $pvBefore = Get-InputText $pvWin
        $s = Start-Process -FilePath $mainExe -ArgumentList "--query", "main-q" -PassThru
        Wait-Until { $s.HasExited } 10000 | Out-Null
        $got = Wait-Until { (Get-InputText $mainWin) -ceq "main-q" } 5000
        Write-Host ("  v0.2系の入力欄: '" + (Get-InputText $mainWin) + "' / 試し版の入力欄: '" + (Get-InputText $pvWin) + "'")
        Check "v54c v0.2系の入力欄に main-q が入る" $got
        Check "v54c v0.2系の窓(HikidashiWindow)が出る" (Wait-Until { @([E2E]::Windows($main.Id) | Where-Object { $_.ClassName -eq "HikidashiWindow" }).Count -gt 0 } 3000)
        Check "v54c 試し版の入力欄は変わらない" ((Get-InputText $pvWin) -ceq $pvBefore)
        Check "v54c 両方のプロセスが残る" ((-not $pv.HasExited) -and (-not $main.HasExited))
        Save-Screen "v54c v0.2系に--query main-q" | Out-Null

        # v54d 試し版を終わらせたあとも, v0.2系は動いている
        $how = Stop-Preview
        Write-Host "  試し版の終わり方: $how"
        Check "v54d 試し版が終わる" ((Get-PvProcs).Count -eq 0)
        Start-Sleep -Milliseconds 1500
        Check "v54d 試し版を終わらせたあともv0.2系は動いている" (-not $main.HasExited)
    } { & $script:reset; Stop-Preview | Out-Null; Ensure-MainApp }

    # X8(v1の11章の9. T2): 試し版を初めて起動したとき(%APPDATA%\Hikidashi-v1\config.tomlがない), v0.2系の設定などを一方向に写す.
    # 写したあとは, 試し版で設定を保存してもv0.2系の設定は変わらない. 起動し直しても写さない
    Invoke-Case "v55 試し版の初回に写す" {
        if (-not $pvExe) { Check "v55 試し版のexeがある(E2E_PREVIEW_EXE)" $false; return }
        # v0.2系を止め, %APPDATA%\Hikidashiを控えて, 写すもののうちconfig.toml, learn.tsv, extensionsだけを置いた状態にする.
        # 前のケースが残したhistory.txt, snapshots.json, scriptsがあると, 写したものの一覧が変わるため. 終わったら控えを戻す
        Reset-PvData
        Get-Process Hikidashi -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
        Wait-Until { @(Get-Process Hikidashi -ErrorAction SilentlyContinue).Count -eq 0 } 5000 | Out-Null
        Start-Sleep -Milliseconds 500
        Remove-Item $pvBak -Recurse -Force -ErrorAction SilentlyContinue
        Move-Item $cfgDir $pvBak
        New-Item -ItemType Directory -Force -Path (Join-Path $cfgDir "extensions") | Out-Null
        $srcCfg = Join-Path $cfgDir "config.toml"
        # [debug] search_logは, 試し版の検索の1行目をログで見るため
        @'
# e2e (v55): v0.2系の設定. 試し版を初めて起動したときに写る
[hotkeys]
selection = "Ctrl+Alt+Space"

[[command]]
name = "e2epv"
run = "notepad.exe"

[debug]
search_log = true
'@ | Set-Content -Encoding utf8NoBOM $srcCfg
        "# Hikidashi learn v1`n" | Set-Content -Encoding utf8NoBOM -NoNewline (Join-Path $cfgDir "learn.tsv")
        @'
export const meta = { api: 1, title: "E2E preview copy", keyword: "pvcopy" };
export function search(q) { return [{ title: "E2E preview copy " + q }]; }
'@ | Set-Content -Encoding utf8NoBOM (Join-Path $cfgDir "extensions\e2epv.js")
        $srcText = Get-Content $srcCfg -Raw
        $srcHash = Get-FileHashOrNull $srcCfg
        $srcFiles = Get-FileList $cfgDir
        $pvCfg = Join-Path $pvDir "config.toml"
        Check "v55a 試し版のconfig.tomlがない状態から始める" (-not (Test-Path $pvCfg))

        $pv = Start-Preview
        $script:E2EProc = $pv
        $ready = Wait-Until { (Get-PvLog) -match "hotkey 1 registered" } 20000
        Show-PvLog (Get-PvLog)
        Check "v55a 試し版の準備ができる(試し版のログにhotkey 1 registered)" $ready
        $copied = "(?m)^\d+ " + [regex]::Escape("preview: copied config.toml, learn.tsv, extensions from $cfgDir") + "\r?$"
        Check "v55a 試し版のログに preview: copied config.toml, learn.tsv, extensions from $cfgDir" (Wait-Until { (Get-PvLog) -match $copied } 5000)
        Check "v55a 試し版のconfig.tomlはv0.2系と同じ中身" ((Test-Path $pvCfg) -and (Get-FileHashOrNull $pvCfg) -eq $srcHash)
        Check "v55a learn.tsvとextensions\e2epv.jsも写る" ((Test-Path (Join-Path $pvDir "learn.tsv")) -and (Test-Path (Join-Path $pvDir "extensions\e2epv.js")))
        # v1の11章の10: v0.2系の設定([extensions]の節がない)を読んだら, 保存して書き換える前にconfig.toml.bak-v0へ写す
        $pvBakV0 = Join-Path $pvDir "config.toml.bak-v0"
        $bakLog = "(?m)^\d+ " + [regex]::Escape("config: saved the v0.2 settings as config.toml.bak-v0") + "\r?$"
        Check "v55a 試し版のログに config: saved the v0.2 settings as config.toml.bak-v0" (Wait-Until { (Get-PvLog) -match $bakLog } 5000)
        Check "v55a config.toml.bak-v0はv0.2系のconfig.tomlと同じ中身" ((Get-FileHashOrNull $pvBakV0) -eq $srcHash)
        if (-not $ready) { return }

        # v55b 試し版の窓でe2epvを打つと, 写したconfig.tomlの[[command]]の行が出る(エイリアスは既定のアプリの索引に頼るので, 写した設定が読まれたことは[[command]]で見る)
        $opened = Open-PvLauncher
        Check "v55b 試し版の窓が開く" $opened
        if (-not $opened) { return }
        Clear-Input
        $n = (Get-PvLog).Length
        [E2E]::Type("e2epv")
        $got = Wait-Until { (Get-PvLogSince $n) -match 'search: "e2epv" [^\r\n]*top "e2epv"' } 3000
        Write-Host ("  " + ((((Get-PvLogSince $n) -split "`n") | Where-Object { $_ -match 'search: "' } | Select-Object -Last 1) -join ""))
        Check "v55b e2epvを打つと写した[[command]]の行(1行目)" $got
        Save-Screen "v55b 試し版でe2epv" | Out-Null

        # v55c 試し版の設定画面で項目を1つ(SearchのShow recent items)変えて保存しても, v0.2系のconfig.tomlは変わらない
        Clear-Input
        Type-Wait "hikidashi settings" 800
        [E2E]::Press($VK.Enter)
        $shown = Wait-Until { [bool](Get-AppWindows | Where-Object { $_.ClassName -eq "HikidashiSettings" }) } 6000
        Check "v55c 試し版の設定画面が出る" $shown
        if (-not $shown) { return }
        $w = Get-AppWindows | Where-Object { $_.ClassName -eq "HikidashiSettings" } | Select-Object -First 1
        Start-Sleep -Milliseconds 800
        # 左の区分の1つ目をクリックしてから, Searchの区分(4つ目)へ(ケース4と同じ)
        [E2E]::Click($w.X + 60, $w.Y + 70, $false)
        Start-Sleep -Milliseconds 300
        [E2E]::Press(0x24) # Home
        foreach ($i in 1..3) { [E2E]::Press($VK.Down); Start-Sleep -Milliseconds 150 }
        Start-Sleep -Milliseconds 800
        $cb = [E2E]::ChildByText($w.Handle, "Button", [string[]]@("Show recent items", "最近使ったものを表示"))
        Check "v55c Show recent itemsのチェックボックスがある" ($cb -ne [IntPtr]::Zero)
        if ($cb -eq [IntPtr]::Zero) { return }
        $before = Get-FileHashOrNull $pvCfg
        $changed = { $h = Get-FileHashOrNull $pvCfg; [bool]($h -and $h -ne $before) }
        $r = [E2E]::Rect($cb)
        [E2E]::Click($r[0] + 12, $r[1] + [int]($r[3] / 2), $false)
        $saved = Wait-Until $changed 3000
        if (-not $saved) {
            # クリックが届かなかったとき(前面でないなど)は, ボタンにBM_CLICKを送る
            Write-Host "  クリックで保存されないので, BM_CLICKを送る"
            [E2E]::Send($cb, 0x00F5) | Out-Null
            $saved = Wait-Until $changed 3000
        }
        Save-Screen "v55c 試し版の設定画面(Search)" | Out-Null
        Check "v55c 試し版の設定を保存した(Hikidashi-v1\config.tomlが変わる)" $saved
        Check "v55c v0.2系のconfig.tomlは変わらない" ((Get-Content $srcCfg -Raw) -ceq $srcText)
        Check "v55c v0.2系のフォルダーのファイルは増えも減りもしない" ((Get-FileList $cfgDir) -eq $srcFiles)
        # 保存したconfig.tomlはv1の形([extensions]がある)になり, 控えはv0.2系の設定のまま
        Check "v55c 保存したconfig.tomlに[extensions]の節がある" ((Get-Content $pvCfg -Raw) -match "(?m)^\[extensions\]")
        Check "v55c config.toml.bak-v0は変わらない" ((Get-FileHashOrNull $pvBakV0) -eq $srcHash)
        [E2E]::Post($w.Handle, 0x0010) | Out-Null # WM_CLOSE
        Wait-Until { -not (Get-AppWindows | Where-Object { $_.ClassName -eq "HikidashiSettings" }) } 3000 | Out-Null

        # v55d 試し版を終わらせて起動し直しても, preview: copiedの行はもう出ない
        $how = Stop-Preview
        Write-Host "  試し版の終わり方: $how"
        $n = (Get-PvLog).Length
        $pv = Start-Preview
        $script:E2EProc = $pv
        $ready = Wait-Until { (Get-PvLogSince $n) -match "hotkey 1 registered" } 20000
        Show-PvLog (Get-PvLogSince $n)
        Check "v55d 起動し直した試し版の準備ができる" $ready
        Check "v55d 起動し直したら preview: copied の行は出ない" ($ready -and -not ((Get-PvLogSince $n) -match "preview: copied"))
        Check "v55d v0.2系のconfig.tomlは変わらない" ((Get-Content $srcCfg -Raw) -ceq $srcText)
        Check "v55d 起動し直したら config: saved ... bak-v0 の行は出ず, 控えも変わらない" ($ready -and -not ((Get-PvLogSince $n) -match "bak-v0") -and (Get-FileHashOrNull $pvBakV0) -eq $srcHash)
        Check "v55 落ちない" (-not $pv.HasExited)
    } {
        & $script:reset
        Stop-Preview | Out-Null
        # v0.2系の%APPDATA%\Hikidashiを控えから戻し, v0.2系を起動し直す(後のケースの前提を崩さないため)
        Get-Process Hikidashi -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
        Wait-Until { @(Get-Process Hikidashi -ErrorAction SilentlyContinue).Count -eq 0 } 5000 | Out-Null
        if (Test-Path $pvBak) {
            Start-Sleep -Milliseconds 500
            Remove-Item $cfgDir -Recurse -Force -ErrorAction SilentlyContinue
            Move-Item $pvBak $cfgDir
        }
        Ensure-MainApp
    }
}
catch {
    Check "例外: $_" $false
}

Complete-E2E -Logs @($log, (Join-Path $cfgDir "config.toml"), (Join-Path $env:APPDATA "Hikidashi-v1\hikidashi.log"))
