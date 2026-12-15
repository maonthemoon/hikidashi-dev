# Windowsアプリのe2eの共通の道具(windows-e2eスキルのテンプレート).
# アプリの言語(C#, Rust, ...)に依存しない. 作ったexeを起動し, キーとマウスを送り, 窓・ファイル・画面で判定する.
#   . (Join-Path $PSScriptRoot "e2e-lib.ps1")   # e2e.ps1の先頭で読み込む
# pwsh(PowerShell 7)で動かす. GitHub Actionsのwindows-latest(使い捨ての環境)用.

$ErrorActionPreference = "Stop"

Add-Type -TypeDefinition @"
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

public sealed class WinInfo
{
    public IntPtr Handle;
    public string Title;
    public string ClassName;
    public int X, Y, Width, Height;
    public bool Foreground;
    public override string ToString()
    {
        return Title + "|" + ClassName + "|" + X + "," + Y + "," + Width + "x" + Height + (Foreground ? "|*" : "");
    }
}

public static class E2E
{
    [DllImport("user32.dll")] static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
    [DllImport("user32.dll")] static extern void mouse_event(uint flags, int dx, int dy, int data, UIntPtr extra);
    [DllImport("user32.dll")] static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] static extern uint SendInput(uint n, INPUT[] inputs, int size);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc cb, IntPtr lParam);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] static extern int GetSystemMetrics(int index);
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr parent, EnumProc cb, IntPtr lParam);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string cls, string title);
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] static extern bool MoveWindow(IntPtr h, int x, int y, int w, int ht, bool repaint);
    [DllImport("user32.dll", EntryPoint = "SendMessageTimeoutW")] static extern IntPtr SendMessageTimeoutPtr(IntPtr h, uint msg, IntPtr w, IntPtr l, uint flags, uint timeout, out IntPtr result);
    [DllImport("user32.dll", EntryPoint = "SendMessageTimeoutW", CharSet = CharSet.Unicode)] static extern IntPtr SendMessageTimeoutText(IntPtr h, uint msg, IntPtr w, StringBuilder l, uint flags, uint timeout, out IntPtr result);
    delegate bool EnumProc(IntPtr h, IntPtr lParam);

    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] struct MOUSEINPUT { public int dx, dy; public uint data, flags, time; public IntPtr extra; }
    [StructLayout(LayoutKind.Sequential)] struct KEYBDINPUT { public ushort vk, scan; public uint flags, time; public IntPtr extra; }
    [StructLayout(LayoutKind.Explicit)] struct INPUTUNION { [FieldOffset(0)] public MOUSEINPUT mi; [FieldOffset(0)] public KEYBDINPUT ki; }
    [StructLayout(LayoutKind.Sequential)] struct INPUT { public uint type; public INPUTUNION u; }

    const uint KEYUP = 2, UNICODE = 4;
    const uint LEFTDOWN = 0x02, LEFTUP = 0x04, RIGHTDOWN = 0x08, RIGHTUP = 0x10, WHEEL = 0x0800;

    // 座標を実際の画素で扱う(拡大率が100%でない環境でも, 窓の位置と画面の画像がずれないように)
    public static void Init() { SetProcessDPIAware(); }

    // 修飾キーを押したまま, キーを1回押す. 例: Press(0x7B, 0x11) で Ctrl+F12
    public static void Press(byte vk, params byte[] mods)
    {
        foreach (byte m in mods) keybd_event(m, 0, 0, UIntPtr.Zero);
        keybd_event(vk, 0, 0, UIntPtr.Zero);
        keybd_event(vk, 0, KEYUP, UIntPtr.Zero);
        for (int i = mods.Length - 1; i >= 0; i--) keybd_event(mods[i], 0, KEYUP, UIntPtr.Zero);
    }

    // 文字をそのまま打つ(キー配列と日本語入力を通さない. 日本語の文字も届く)
    public static void Type(string text)
    {
        List<INPUT> list = new List<INPUT>();
        foreach (char c in text)
        {
            foreach (uint f in new uint[] { UNICODE, UNICODE | KEYUP })
            {
                INPUT i = new INPUT();
                i.type = 1;
                i.u.ki.scan = c;
                i.u.ki.flags = f;
                list.Add(i);
            }
        }
        SendInput((uint)list.Count, list.ToArray(), Marshal.SizeOf(typeof(INPUT)));
    }

    public static void MoveTo(int x, int y) { SetCursorPos(x, y); }

    public static void Click(int x, int y, bool right)
    {
        SetCursorPos(x, y);
        Thread.Sleep(50);
        mouse_event(right ? RIGHTDOWN : LEFTDOWN, 0, 0, 0, UIntPtr.Zero);
        mouse_event(right ? RIGHTUP : LEFTUP, 0, 0, 0, UIntPtr.Zero);
    }

    public static void DoubleClick(int x, int y)
    {
        Click(x, y, false);
        Thread.Sleep(80);
        Click(x, y, false);
    }

    // 左ボタンを押したまま, 途中を通って動かす(ドラッグとして認識させるため)
    public static void Drag(int x1, int y1, int x2, int y2)
    {
        SetCursorPos(x1, y1);
        Thread.Sleep(50);
        mouse_event(LEFTDOWN, 0, 0, 0, UIntPtr.Zero);
        for (int s = 1; s <= 10; s++)
        {
            SetCursorPos(x1 + (x2 - x1) * s / 10, y1 + (y2 - y1) * s / 10);
            Thread.Sleep(20);
        }
        mouse_event(LEFTUP, 0, 0, 0, UIntPtr.Zero);
    }

    public static void Wheel(int x, int y, int notches)
    {
        SetCursorPos(x, y);
        mouse_event(WHEEL, 0, 0, notches * 120, UIntPtr.Zero);
    }

    // そのプロセスの見えている窓(大きさが0のものは除く)
    public static WinInfo[] Windows(int pid)
    {
        List<WinInfo> list = new List<WinInfo>();
        IntPtr fg = GetForegroundWindow();
        EnumWindows(delegate(IntPtr h, IntPtr l)
        {
            uint p;
            GetWindowThreadProcessId(h, out p);
            if (p != pid || !IsWindowVisible(h)) return true;
            RECT r;
            GetWindowRect(h, out r);
            if (r.Right - r.Left <= 0 || r.Bottom - r.Top <= 0) return true;
            StringBuilder title = new StringBuilder(256), cls = new StringBuilder(256);
            GetWindowText(h, title, 256);
            GetClassName(h, cls, 256);
            WinInfo w = new WinInfo();
            w.Handle = h; w.Title = title.ToString(); w.ClassName = cls.ToString();
            w.X = r.Left; w.Y = r.Top; w.Width = r.Right - r.Left; w.Height = r.Bottom - r.Top;
            w.Foreground = h == fg;
            list.Add(w);
            return true;
        }, IntPtr.Zero);
        return list.ToArray();
    }

    public static bool Focus(IntPtr h) { return SetForegroundWindow(h); }

    static string ClassOf(IntPtr h)
    {
        StringBuilder cls = new StringBuilder(256);
        GetClassName(h, cls, 256);
        return cls.ToString();
    }

    // そのクラス名の最上位の窓(見えていないものも). pidが0ならどのプロセスでも. なければIntPtr.Zero
    public static IntPtr FindTop(string cls, int pid)
    {
        IntPtr found = IntPtr.Zero;
        EnumWindows(delegate(IntPtr h, IntPtr l)
        {
            uint p;
            GetWindowThreadProcessId(h, out p);
            if ((pid != 0 && p != pid) || !string.Equals(ClassOf(h), cls, StringComparison.Ordinal)) return true;
            found = h;
            return false;
        }, IntPtr.Zero);
        return found;
    }

    // 子の窓の1つ目(クラス名で). なければIntPtr.Zero
    public static IntPtr Child(IntPtr parent, string cls)
    {
        if (parent == IntPtr.Zero) return IntPtr.Zero;
        return FindWindowEx(parent, IntPtr.Zero, cls, null);
    }

    // 窓の文字(入力欄なら中身, ボタンなら表示の文字). 別のプロセスの窓でも読めるようWM_GETTEXTを送る. 読めなければnull
    public static string Text(IntPtr h)
    {
        if (h == IntPtr.Zero) return null;
        IntPtr len;
        if (SendMessageTimeoutPtr(h, 0x000E, IntPtr.Zero, IntPtr.Zero, 2, 2000, out len) == IntPtr.Zero) return null;
        StringBuilder sb = new StringBuilder(len.ToInt32() + 1);
        IntPtr got;
        if (SendMessageTimeoutText(h, 0x000D, (IntPtr)sb.Capacity, sb, 2, 2000, out got) == IntPtr.Zero) return null;
        return sb.ToString();
    }

    // 子孫の窓のうち, クラス名が同じで文字がtextsのどれかと同じもの. なければIntPtr.Zero
    public static IntPtr ChildByText(IntPtr parent, string cls, string[] texts)
    {
        IntPtr found = IntPtr.Zero;
        if (parent == IntPtr.Zero) return found;
        EnumChildWindows(parent, delegate(IntPtr h, IntPtr l)
        {
            if (!string.Equals(ClassOf(h), cls, StringComparison.OrdinalIgnoreCase)) return true;
            string t = Text(h);
            if (t == null || Array.IndexOf(texts, t) < 0) return true;
            found = h;
            return false;
        }, IntPtr.Zero);
        return found;
    }

    // 窓の位置と大きさ: x, y, 幅, 高さ
    public static int[] Rect(IntPtr h)
    {
        RECT r;
        GetWindowRect(h, out r);
        return new int[] { r.Left, r.Top, r.Right - r.Left, r.Bottom - r.Top };
    }

    // 窓を動かす(位置と大きさ. 画面の座標). 別のプロセスの窓でもよい
    public static bool Move(IntPtr h, int x, int y, int w, int ht) { return h != IntPtr.Zero && MoveWindow(h, x, y, w, ht, true); }

    // 子孫の窓のうち見えているもの. Titleには窓の文字(WM_GETTEXT)を入れる. 部品の位置が変わっても, 文字で探して押せるように
    public static WinInfo[] VisibleChildren(IntPtr parent)
    {
        List<WinInfo> list = new List<WinInfo>();
        if (parent == IntPtr.Zero) return list.ToArray();
        EnumChildWindows(parent, delegate(IntPtr h, IntPtr l)
        {
            if (!IsWindowVisible(h)) return true;
            RECT r;
            GetWindowRect(h, out r);
            if (r.Right - r.Left <= 0 || r.Bottom - r.Top <= 0) return true;
            WinInfo w = new WinInfo();
            string t = Text(h);
            w.Handle = h; w.Title = t == null ? "" : t; w.ClassName = ClassOf(h);
            w.X = r.Left; w.Y = r.Top; w.Width = r.Right - r.Left; w.Height = r.Bottom - r.Top;
            list.Add(w);
            return true;
        }, IntPtr.Zero);
        return list.ToArray();
    }

    // LISTBOXの行の文字(LB_GETCOUNT, LB_GETTEXTLEN, LB_GETTEXT). 別のプロセスの窓でも読める. 読めなければnull
    public static string[] ListTexts(IntPtr h)
    {
        IntPtr n;
        if (h == IntPtr.Zero || SendMessageTimeoutPtr(h, 0x018B, IntPtr.Zero, IntPtr.Zero, 2, 2000, out n) == IntPtr.Zero) return null;
        int count = n.ToInt32();
        if (count < 0) return null;
        string[] items = new string[count];
        for (int i = 0; i < count; i++)
        {
            IntPtr len;
            if (SendMessageTimeoutPtr(h, 0x018A, (IntPtr)i, IntPtr.Zero, 2, 2000, out len) == IntPtr.Zero) return null;
            int ln = len.ToInt32();
            if (ln < 0) return null;
            StringBuilder sb = new StringBuilder(ln + 1);
            IntPtr got;
            if (SendMessageTimeoutText(h, 0x0189, (IntPtr)i, sb, 2, 2000, out got) == IntPtr.Zero) return null;
            items[i] = sb.ToString();
        }
        return items;
    }

    // メッセージを送る(待たない)
    public static bool Post(IntPtr h, uint msg) { return h != IntPtr.Zero && PostMessage(h, msg, IntPtr.Zero, IntPtr.Zero); }

    // メッセージを送って, 処理が済むまで待つ(2秒まで). 例: BM_CLICK(0x00F5)
    public static bool Send(IntPtr h, uint msg)
    {
        IntPtr r;
        return h != IntPtr.Zero && SendMessageTimeoutPtr(h, msg, IntPtr.Zero, IntPtr.Zero, 2, 2000, out r) != IntPtr.Zero;
    }

    // 全モニターを合わせた範囲: x, y, 幅, 高さ
    public static int[] VirtualScreen()
    {
        return new int[] { GetSystemMetrics(76), GetSystemMetrics(77), GetSystemMetrics(78), GetSystemMetrics(79) };
    }
}
"@
Add-Type -AssemblyName System.Drawing
[E2E]::Init()

# よく使う仮想キーコード. ほかは https://learn.microsoft.com/windows/win32/inputdev/virtual-key-codes
$VK = @{
    Back = 0x08; Tab = 0x09; Enter = 0x0D; Shift = 0x10; Ctrl = 0x11; Alt = 0x12; Esc = 0x1B; Space = 0x20
    Left = 0x25; Up = 0x26; Right = 0x27; Down = 0x28; Delete = 0x2E; Win = 0x5B
    F1 = 0x70; F2 = 0x71; F3 = 0x72; F4 = 0x73; F5 = 0x74; F6 = 0x75
    F7 = 0x76; F8 = 0x77; F9 = 0x78; F10 = 0x79; F11 = 0x7A; F12 = 0x7B
}
foreach ($c in [char[]]"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789") { $VK["$c"] = [byte][int]$c }

$script:E2EProc = $null
$script:E2EFailed = 0
$script:E2ECases = ""
$script:E2EExternal = @()
$script:E2ESeen = @()
$script:E2ESkipped = 0
$script:E2EShotNo = 0
$script:E2ECleanupProcs = @()
$script:E2ELogPath = ""
$script:E2ECaseLogStart = 0
$script:E2EScreens = if ($env:E2E_SCREENS) { $env:E2E_SCREENS } else { Join-Path (Get-Location) "e2e-screens" }
New-Item -ItemType Directory -Force -Path $script:E2EScreens | Out-Null

# 自分のPCで動かさない(設定ファイルを書き換え, キーとマウスを勝手に動かすため).
# 使い捨ての仮想マシンなどで動かすときだけ, E2E_ALLOW_LOCAL=1 で外す.
function Assert-E2EEnvironment {
    if ($env:GITHUB_ACTIONS -ne "true" -and $env:E2E_ALLOW_LOCAL -ne "1") {
        throw "e2eはGitHub Actionsの使い捨ての環境で動かします(自分のPCの設定を書き換えるため). 使い捨ての環境なら E2E_ALLOW_LOCAL=1 を付けてください."
    }
}

function Wait-Until([scriptblock]$Cond, [int]$Ms = 10000) {
    $w0 = [Diagnostics.Stopwatch]::StartNew(); $wk = "W " + (Split-Path -Leaf $MyInvocation.ScriptName) + ":" + $MyInvocation.ScriptLineNumber
    try { return (Wait-UntilCore $Cond $Ms) } finally { Add-E2ETime $wk $w0.ElapsedMilliseconds }
}
function Wait-UntilCore([scriptblock]$Cond, [int]$Ms) {
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while ($sw.ElapsedMilliseconds -lt $Ms) {
        if (& $Cond) { return $true }
        Microsoft.PowerShell.Utility\Start-Sleep -Milliseconds 100
    }
    return $false
}

# アプリを起動し, 準備ができるまで待つ. 起動直後の入力は取りこぼしやすいので, ReadyWhenで準備のしるしを待つ
# (例: トレイの窓ができる, ログに1行出る). なければ Ms だけ待つ.
function Start-App([string]$Exe, [string[]]$ArgumentList = @(), [scriptblock]$ReadyWhen = $null, [int]$Ms = 3000) {
    $p = @{ FilePath = (Resolve-Path $Exe).Path; PassThru = $true }
    if ($ArgumentList.Count -gt 0) { $p.ArgumentList = $ArgumentList }
    $script:E2EProc = Start-Process @p
    if ($ReadyWhen) {
        if (-not (Wait-Until $ReadyWhen 15000)) { throw "起動しても準備ができません" }
        Start-Sleep -Milliseconds 500
    }
    else { Start-Sleep -Milliseconds $Ms }
    return $script:E2EProc
}

function Get-AppWindows { if ($script:E2EProc) { @([E2E]::Windows($script:E2EProc.Id)) } else { @() } }

# 画面全体(全モニター)をPNGで保存する. ActionsのartifactにしてAIや人が見る
function Save-Screen([string]$Name) {
    $script:E2EShotNo++
    $safe = ($Name -replace '[\\/:*?"<>|\s]', '_')
    $path = Join-Path $script:E2EScreens ("{0:D2}_{1}.png" -f $script:E2EShotNo, $safe)
    $v = [E2E]::VirtualScreen()
    $bmp = New-Object System.Drawing.Bitmap $v[2], $v[3]
    try {
        $g = [System.Drawing.Graphics]::FromImage($bmp)
        try { $g.CopyFromScreen($v[0], $v[1], 0, 0, $bmp.Size) } finally { $g.Dispose() }
        $bmp.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
    }
    finally { $bmp.Dispose() }
    return $path
}

# 画面の1点の色("#RRGGBB"). 画像を保存せずに色で判定したいとき
function Get-PixelColor([int]$X, [int]$Y) {
    $bmp = New-Object System.Drawing.Bitmap 1, 1
    try {
        $g = [System.Drawing.Graphics]::FromImage($bmp)
        try { $g.CopyFromScreen($X, $Y, 0, 0, $bmp.Size) } finally { $g.Dispose() }
        $c = $bmp.GetPixel(0, 0)
        return ("#{0:X2}{1:X2}{2:X2}" -f $c.R, $c.G, $c.B)
    }
    finally { $bmp.Dispose() }
}

# 判定. 失敗したら, そのときの窓の一覧と画面と, アプリのログの最後を残す
function Check([string]$Name, [bool]$Ok) {
    if ($Ok) { Write-Host "PASS $Name"; return }
    Write-Host "FAIL $Name"
    Write-Host ("  窓: " + ((Get-AppWindows | ForEach-Object { $_.ToString() }) -join " / "))
    try { Write-Host ("  画面: " + (Split-Path -Leaf (Save-Screen "FAIL_$Name"))) } catch { Write-Host "  画面を保存できません: $_" }
    try { Write-FailLog } catch { Write-Host "  ログを読めません: $_" }
    $script:E2EFailed++
}

# 回すケースを選ぶ(変えた所とその影響に絞るため). ケースはInvoke-Caseの名前の最初の語(例: "6 画像を貼る"の"6")で選ぶ.
#   ""       : 外のサービスに頼るケース($External)を除いて全部
#   "all"    : 全部
#   "2,5,14" : その番号だけ(外のサービスに頼るケースも, 番号を書けば回す)
function Select-E2ECases([string]$Cases, [string[]]$External = @()) {
    $script:E2ECases = "$Cases".Trim()
    $script:E2EExternal = $External
    $what = if (-not $script:E2ECases) { "外のサービスに頼るもの(" + ($External -join ",") + ")を除いて全部" } elseif ($script:E2ECases -eq "all") { "全部" } else { $script:E2ECases }
    Write-Host "--- 回すケース: $what"
}
function Test-E2ECase([string]$Name) {
    $id = ($Name.Trim() -split '\s+')[0]
    $c = $script:E2ECases
    if (-not $c) { return -not ($script:E2EExternal -contains $id) }
    if ($c -eq "all") { return $true }
    return (@($c -split '[,\s]+') -contains $id)
}

# ケースの後始末. ケースの中で起動した, 名前を挙げたプロセス(例: ブラウザー)を, ケースの終わりに止める.
# ケースが開いたままにした窓が次のケースの判定に響かないようにするため(例: 残ったブラウザーで, 次のケースが新しい窓を見つけられない).
# ケースの前から動いていたものは止めない.
#   Set-E2ECaseCleanup -Processes @("msedge", "chrome")
function Set-E2ECaseCleanup([string[]]$Processes) { $script:E2ECleanupProcs = $Processes }
function Get-E2ECleanupPids { @(Get-Process $script:E2ECleanupProcs -ErrorAction SilentlyContinue | ForEach-Object { $_.Id }) }

# アプリのログ. 設定すると, Get-CaseLogがケースの始まりから後のログだけを返す.
# 前のケースが書いた行を拾って判定を誤らないようにするため. 起動時の行など, 前からの行を見るときはGet-E2EFullLog.
#   Set-E2ELog (Join-Path $env:APPDATA "MyApp\app.log")
function Set-E2ELog([string]$Path) { $script:E2ELogPath = $Path }
function Get-E2EFullLog { if ($script:E2ELogPath -and (Test-Path $script:E2ELogPath)) { Get-Content $script:E2ELogPath -Raw } else { "" } }
function Get-CaseLog {
    $l = Get-E2EFullLog
    # ログが作り直されて短くなったときは, 全部を返す
    if ($l.Length -ge $script:E2ECaseLogStart) { $l.Substring($script:E2ECaseLogStart) } else { $l }
}

# ケースがふだんと別の場所のログを使うとき(設定のフォルダーを変えて起動するなど)に, ケースの中で呼ぶ.
# 落ちたときに, このログの最後も出す. ケースの終わりに忘れる.
#   Add-E2ECaseLog (Join-Path $fixture "appdata\MyApp\app.log")
function Add-E2ECaseLog([string]$Path) { $script:E2ECaseLogs = @($script:E2ECaseLogs) + $Path }

# 落ちたときに, ケースの始まりから後のログの最後の12行を出す(Checkが呼ぶ). ケースごとに最初の失敗だけ.
# 落ちた場所にログがないと, 原因を推測で直して1往復増えるため. "  ログ: "の行は remote-e2e.sh が拾う
function Write-FailLog {
    if ($script:E2EFailLogShown) { return }
    $logs = @()
    if ($script:E2ELogPath) { $logs += , @($script:E2ELogPath, (Get-CaseLog)) }
    foreach ($p in @($script:E2ECaseLogs | Where-Object { $_ })) {
        $logs += , @($p, $(if (Test-Path $p) { Get-Content $p -Raw } else { "" }))
    }
    foreach ($l in $logs) {
        $lines = @("$($l[1])" -split '\r?\n' | Where-Object { $_.Trim() })
        if ($lines.Count -eq 0) { Write-Host "  ログ: ($($l[0]) にこのケースの行がない)"; continue }
        Write-Host "  ログ: $($l[0]) の最後"
        $lines | Select-Object -Last 12 | ForEach-Object {
            Write-Host ("  ログ:   " + $(if ($_.Length -gt 200) { $_.Substring(0, 200) + "…" } else { $_ }))
        }
    }
    # ケースの外(起動の確認など)では, 毎回出す
    $script:E2EFailLogShown = [bool]$script:E2EInCase
}

# 1つの確認のまとまり. 例外が出ても次のまとまりに進む. Resetで次に持ち越さない状態に戻す.
# Select-E2ECasesで選ばれていないケースは回さない
function Invoke-Case([string]$Name, [scriptblock]$Body, [scriptblock]$Reset = $null) {
    $script:E2ESeen += ($Name.Trim() -split '\s+')[0]
    if (-not (Test-E2ECase $Name)) { $script:E2ESkipped++; return }
    $script:E2ECurCase = ($Name.Trim() -split '\s+')[0]
    $script:E2ECaseLogStart = (Get-E2EFullLog).Length
    $script:E2EInCase = $true
    $script:E2EFailLogShown = $false
    $script:E2ECaseLogs = @()
    $before = if ($script:E2ECleanupProcs) { Get-E2ECleanupPids } else { @() }
    try { & $Body }
    catch { Check "$Name (例外: $_)" $false }
    finally {
        if ($Reset) { try { & $Reset } catch { Write-Host "  戻せません: $_" } }
        if ($script:E2ECleanupProcs) {
            $new = @(Get-E2ECleanupPids | Where-Object { $before -notcontains $_ })
            if ($new.Count -gt 0) {
                Write-Host ("  後始末: ケースの中で起動した " + ($script:E2ECleanupProcs -join ", ") + " を止める($($new.Count)個)")
                $new | ForEach-Object { Stop-Process -Id $_ -Force -ErrorAction SilentlyContinue }
                Start-Sleep -Milliseconds 500
            }
        }
        $script:E2ECaseLogStart = 0
        $script:E2EInCase = $false
        $script:E2EFailLogShown = $false
        $script:E2ECaseLogs = @()
    }
}

# 最後に呼ぶ. アプリを止め, ログを出し, 結果で終了コードを決める
function Complete-E2E([string[]]$Logs = @()) {
    try { Save-Screen "last" | Out-Null } catch { }
    if ($script:E2EProc -and -not $script:E2EProc.HasExited) { $script:E2EProc | Stop-Process -Force }
    # 番号を書いて選んだのに, その番号のケースがない(書き間違い)ときは落とす. 何も回さずに合格にしないため
    if ($script:E2ECases -and $script:E2ECases -ne "all") {
        foreach ($id in @($script:E2ECases -split '[,\s]+' | Where-Object { $_ })) {
            if ($script:E2ESeen -notcontains $id) { Check "ケース $id がない(選ぶ番号を確かめる)" $false }
        }
    }
    Write-E2ETimes
    if ($script:E2ESkipped -gt 0) { Write-Host "--- 選んでいないので回さなかったケース: $($script:E2ESkipped)件" }
    foreach ($log in $Logs) {
        if (Test-Path $log) { Write-Host "--- $log"; Get-Content $log }
    }
    Write-Host $(if ($script:E2EFailed -eq 0) { "ALL PASS" } else { "$($script:E2EFailed) FAILED" })
    exit $(if ($script:E2EFailed -eq 0) { 0 } else { 1 })
}

# 待ちの計測: 待った場所(ファイル:行)とケースごとの回数と合計時間を, 最後にTIMEの行で出す. Sは決まった待ち(Start-Sleep), WはWait-Until.
# e2eの時間がどこにかかっているかを見て, 決まった待ちを条件の待ちに置き換えるため(2026-12-09)
$script:E2ETimes = @{}
function Add-E2ETime([string]$Key, [double]$Ms) {
    $id = if ($script:E2ECurCase) { $script:E2ECurCase } else { "-" }
    $k = "$Key [$id]"
    if (-not $script:E2ETimes.ContainsKey($k)) { $script:E2ETimes[$k] = @(0, 0.0) }
    $script:E2ETimes[$k][0]++; $script:E2ETimes[$k][1] += $Ms
}
function Start-Sleep {
    param([Parameter(Position = 0)][double]$Seconds, [int]$Milliseconds)
    $ms = if ($PSBoundParameters.ContainsKey('Milliseconds')) { $Milliseconds } else { [int]($Seconds * 1000) }
    Add-E2ETime ("S " + (Split-Path -Leaf $MyInvocation.ScriptName) + ":" + $MyInvocation.ScriptLineNumber) $ms
    Microsoft.PowerShell.Utility\Start-Sleep -Milliseconds $ms
}
function Write-E2ETimes {
    Write-Host "--- 待ちの計測"
    foreach ($e in ($script:E2ETimes.GetEnumerator() | Sort-Object { $_.Value[1] } -Descending)) {
        Write-Host ("TIME {0} n={1} ms={2:F0}" -f $e.Key, $e.Value[0], $e.Value[1])
    }
}
