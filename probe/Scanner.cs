using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;

namespace HikidashiProbe
{
    // 索引の素朴な形: 名前と親の番号だけを持つ.
    internal sealed class NameIndex
    {
        public readonly List<string> Names = new List<string>(1 << 16);
        public readonly List<int> Parents = new List<int>(1 << 16);

        public int Count { get { return Names.Count; } }

        public int Add(string name, int parent)
        {
            Names.Add(name);
            Parents.Add(parent);
            return Names.Count - 1;
        }
    }

    internal sealed class ScanResult
    {
        public string Label;
        public string Root;
        public long Files;
        public long Dirs;
        public long SkippedExcluded;
        public long SkippedLinks;
        public long NameChars;
        public int MaxDepth;
        public double Seconds;
        public bool TimedOut;
        public double FirstDirMs = -1;
        public double SlowestDirMs;
        public long SlowDirs;      // 100ms以上
        public long VerySlowDirs;  // 1秒以上
        public readonly Dictionary<int, long> Errors = new Dictionary<int, long>();
        public readonly Dictionary<uint, long> ReparseTags = new Dictionary<uint, long>();
        public long AttrOffline, AttrRecallOnOpen, AttrRecallOnDataAccess, AttrPinned, AttrUnpinned, AttrReparse;
    }

    // FindFirstFileEx(FindExInfoBasic, 大きなバッファ)でフォルダーをたどる.
    internal static class Scanner
    {
        private const int FindExInfoBasic = 1;
        private const int FindExSearchNameMatch = 0;
        private const int FIND_FIRST_EX_LARGE_FETCH = 2;
        private const uint ATTR_DIRECTORY = 0x10;
        private const uint ATTR_REPARSE_POINT = 0x400;
        private const uint ATTR_OFFLINE = 0x1000;
        private const uint ATTR_RECALL_ON_OPEN = 0x40000;
        private const uint ATTR_PINNED = 0x80000;
        private const uint ATTR_UNPINNED = 0x100000;
        private const uint ATTR_RECALL_ON_DATA_ACCESS = 0x400000;
        private const uint IO_REPARSE_TAG_MOUNT_POINT = 0xA0000003;
        private const uint IO_REPARSE_TAG_SYMLINK = 0xA000000C;
        private static readonly IntPtr INVALID_HANDLE_VALUE = new IntPtr(-1);

        // どの深さでも飛ばすフォルダー名(D1, D4).
        private static readonly HashSet<string> ExcludedNames = new HashSet<string>(StringComparer.OrdinalIgnoreCase)
        {
            "node_modules", ".git", ".venv", "venv", "__pycache__", ".cache", ".gradle", ".m2", ".nuget",
            "$RECYCLE.BIN", "System Volume Information"
        };

        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        private struct WIN32_FIND_DATAW
        {
            public uint dwFileAttributes;
            public System.Runtime.InteropServices.ComTypes.FILETIME ftCreationTime;
            public System.Runtime.InteropServices.ComTypes.FILETIME ftLastAccessTime;
            public System.Runtime.InteropServices.ComTypes.FILETIME ftLastWriteTime;
            public uint nFileSizeHigh;
            public uint nFileSizeLow;
            public uint dwReserved0;
            public uint dwReserved1;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 260)]
            public string cFileName;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 14)]
            public string cAlternateFileName;
        }

        [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
        private static extern IntPtr FindFirstFileExW(string lpFileName, int fInfoLevelId, out WIN32_FIND_DATAW lpFindFileData,
            int fSearchOp, IntPtr lpSearchFilter, int dwAdditionalFlags);

        [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
        private static extern bool FindNextFileW(IntPtr hFindFile, out WIN32_FIND_DATAW lpFindFileData);

        [DllImport("kernel32.dll")]
        private static extern bool FindClose(IntPtr hFindFile);

        [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
        private static extern bool GetVolumePathNameW(string lpszFileName, StringBuilder lpszVolumePathName, int cchBufferLength);

        [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
        private static extern bool GetVolumeInformationW(string lpRootPathName, StringBuilder lpVolumeNameBuffer, int nVolumeNameSize,
            out uint lpVolumeSerialNumber, out uint lpMaximumComponentLength, out uint lpFileSystemFlags,
            StringBuilder lpFileSystemNameBuffer, int nFileSystemNameSize);

        private struct Entry
        {
            public string Path;
            public int Index;
            public int Depth;
            public Entry(string path, int index, int depth) { Path = path; Index = index; Depth = depth; }
        }

        // index がnullなら数えるだけ(2回目の走査).
        public static ScanResult Scan(string label, string root, ICollection<string> excludePaths, NameIndex index, TimeSpan limit)
        {
            ScanResult r = new ScanResult();
            r.Label = label;
            r.Root = root;
            root = root.TrimEnd('\\');

            HashSet<string> exclude = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            if (excludePaths != null)
                foreach (string p in excludePaths)
                    exclude.Add(p.TrimEnd('\\'));

            Program.Log("[" + label + "] " + r.Root);
            Program.Log("  ファイルシステム: " + VolumeInfo(r.Root));

            Stack<Entry> stack = new Stack<Entry>();
            int rootIndex = index != null ? index.Add(root, -1) : -1;
            stack.Push(new Entry(root, rootIndex, 0));

            Stopwatch total = Stopwatch.StartNew();
            Stopwatch dirWatch = new Stopwatch();
            long lastProgress = 0;

            while (stack.Count > 0)
            {
                if (total.Elapsed > limit)
                {
                    r.TimedOut = true;
                    break;
                }
                Entry e = stack.Pop();
                if (e.Depth > r.MaxDepth) r.MaxDepth = e.Depth;

                dirWatch.Restart();
                WIN32_FIND_DATAW fd;
                IntPtr h = FindFirstFileExW(ForApi(e.Path) + "\\*", FindExInfoBasic, out fd, FindExSearchNameMatch, IntPtr.Zero, FIND_FIRST_EX_LARGE_FETCH);
                if (h == INVALID_HANDLE_VALUE)
                {
                    int err = Marshal.GetLastWin32Error();
                    long n;
                    r.Errors.TryGetValue(err, out n);
                    r.Errors[err] = n + 1;
                    continue;
                }
                try
                {
                    do
                    {
                        string name = fd.cFileName;
                        if (name == "." || name == "..")
                            continue;
                        uint attr = fd.dwFileAttributes;
                        if ((attr & ATTR_REPARSE_POINT) != 0)
                        {
                            long n;
                            r.ReparseTags.TryGetValue(fd.dwReserved0, out n);
                            r.ReparseTags[fd.dwReserved0] = n + 1;
                        }

                        if ((attr & ATTR_DIRECTORY) != 0)
                        {
                            string full = e.Path + "\\" + name;
                            if (ExcludedNames.Contains(name) || exclude.Contains(full))
                            {
                                r.SkippedExcluded++;
                                continue;
                            }
                            // ジャンクションとシンボリックリンクはたどらない(ループと重複を避ける). クラウドのフォルダーはたどる.
                            if ((attr & ATTR_REPARSE_POINT) != 0 &&
                                (fd.dwReserved0 == IO_REPARSE_TAG_MOUNT_POINT || fd.dwReserved0 == IO_REPARSE_TAG_SYMLINK))
                            {
                                r.SkippedLinks++;
                                continue;
                            }
                            r.Dirs++;
                            r.NameChars += name.Length;
                            int idx = index != null ? index.Add(name, e.Index) : -1;
                            stack.Push(new Entry(full, idx, e.Depth + 1));
                        }
                        else
                        {
                            r.Files++;
                            r.NameChars += name.Length;
                            CountAttributes(r, attr);
                            if (index != null) index.Add(name, e.Index);
                        }
                    } while (FindNextFileW(h, out fd));
                }
                finally
                {
                    FindClose(h);
                }

                double ms = dirWatch.Elapsed.TotalMilliseconds;
                if (r.FirstDirMs < 0) r.FirstDirMs = ms;
                if (ms > r.SlowestDirMs) r.SlowestDirMs = ms;
                if (ms >= 100) r.SlowDirs++;
                if (ms >= 1000) r.VerySlowDirs++;

                long now = total.ElapsedMilliseconds;
                if (now - lastProgress >= 1000)
                {
                    lastProgress = now;
                    Console.Write("\r  ... " + (r.Files + r.Dirs).ToString("N0") + "件, " + (now / 1000) + "秒   ");
                }
            }
            r.Seconds = total.Elapsed.TotalSeconds;
            Console.Write("\r                                        \r");
            Write(r);
            return r;
        }

        private static void CountAttributes(ScanResult r, uint attr)
        {
            if ((attr & ATTR_OFFLINE) != 0) r.AttrOffline++;
            if ((attr & ATTR_RECALL_ON_OPEN) != 0) r.AttrRecallOnOpen++;
            if ((attr & ATTR_RECALL_ON_DATA_ACCESS) != 0) r.AttrRecallOnDataAccess++;
            if ((attr & ATTR_PINNED) != 0) r.AttrPinned++;
            if ((attr & ATTR_UNPINNED) != 0) r.AttrUnpinned++;
            if ((attr & ATTR_REPARSE_POINT) != 0) r.AttrReparse++;
        }

        // 長いパスだけ \\?\ を付ける.
        private static string ForApi(string path)
        {
            if (path.Length < 240 || path.StartsWith(@"\\?\"))
                return path;
            if (path.StartsWith(@"\\"))
                return @"\\?\UNC\" + path.Substring(2);
            return @"\\?\" + path;
        }

        private static string VolumeInfo(string path)
        {
            try
            {
                StringBuilder vol = new StringBuilder(1024);
                if (!GetVolumePathNameW(path, vol, vol.Capacity))
                    return "不明(GetVolumePathName失敗 " + Marshal.GetLastWin32Error() + ")";
                StringBuilder label = new StringBuilder(261);
                StringBuilder fs = new StringBuilder(261);
                uint serial, maxLen, flags;
                if (!GetVolumeInformationW(vol.ToString(), label, label.Capacity, out serial, out maxLen, out flags, fs, fs.Capacity))
                    return "不明(ボリューム " + vol + ", GetVolumeInformation失敗 " + Marshal.GetLastWin32Error() + ")";
                return fs + " (ボリューム " + vol + ", フラグ 0x" + flags.ToString("X8") + ")";
            }
            catch (Exception ex)
            {
                return "不明(" + ex.Message + ")";
            }
        }

        private static void Write(ScanResult r)
        {
            long items = r.Files + r.Dirs;
            Program.Log("  ファイル " + r.Files.ToString("N0") + ", フォルダー " + r.Dirs.ToString("N0") +
                ", 時間 " + r.Seconds.ToString("F1") + "秒" + (r.TimedOut ? " (打ち切り)" : "") +
                ", 毎秒 " + (r.Seconds > 0 ? (items / r.Seconds).ToString("N0") : "-") + "件");
            Program.Log("  フォルダー1つを読む時間: 最初 " + r.FirstDirMs.ToString("F0") + " ms, 最大 " + r.SlowestDirMs.ToString("F0") +
                " ms, 100ms以上 " + r.SlowDirs.ToString("N0") + "個, 1秒以上 " + r.VerySlowDirs.ToString("N0") + "個");
            Program.Log("  最大の深さ " + r.MaxDepth + ", 名前の平均 " + (items > 0 ? ((double)r.NameChars / items).ToString("F1") : "-") +
                "文字, 除外 " + r.SkippedExcluded.ToString("N0") + ", リンクで飛ばした " + r.SkippedLinks.ToString("N0"));
            if (r.Errors.Count > 0)
            {
                List<string> parts = new List<string>();
                foreach (KeyValuePair<int, long> kv in r.Errors)
                    parts.Add(ErrorName(kv.Key) + " " + kv.Value.ToString("N0"));
                Program.Log("  読めなかったフォルダー: " + string.Join(", ", parts.ToArray()));
            }
            Program.Log("  ファイルの属性: OFFLINE " + r.AttrOffline.ToString("N0") + ", RECALL_ON_OPEN " + r.AttrRecallOnOpen.ToString("N0") +
                ", RECALL_ON_DATA_ACCESS " + r.AttrRecallOnDataAccess.ToString("N0") + ", PINNED " + r.AttrPinned.ToString("N0") +
                ", UNPINNED " + r.AttrUnpinned.ToString("N0") + ", REPARSE " + r.AttrReparse.ToString("N0"));
            if (r.ReparseTags.Count > 0)
            {
                List<string> parts = new List<string>();
                foreach (KeyValuePair<uint, long> kv in r.ReparseTags)
                    parts.Add("0x" + kv.Key.ToString("X8") + " " + kv.Value.ToString("N0"));
                Program.Log("  再解析ポイントの種類: " + string.Join(", ", parts.ToArray()));
            }
            Program.Log("");
        }

        private static string ErrorName(int code)
        {
            switch (code)
            {
                case 2: return "見つからない(2)";
                case 3: return "パスがない(3)";
                case 5: return "アクセス拒否(5)";
                case 21: return "準備ができていない(21)";
                case 53: return "ネットワークパスが見つからない(53)";
                case 59: return "ネットワークエラー(59)";
                case 64: return "ネットワーク名が使えない(64)";
                case 1920: return "ファイルにアクセスできない(1920)";
                default: return "エラー" + code;
            }
        }
    }
}
