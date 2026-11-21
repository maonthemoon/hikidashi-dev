using System;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using Microsoft.Win32;

namespace HikidashiProbe
{
    // PCの情報, ドライブ, WSL, Chrome, Box Driveの手元のデータを調べる.
    internal static class EnvInfo
    {
        [StructLayout(LayoutKind.Sequential)]
        private struct MEMORYSTATUSEX
        {
            public uint dwLength;
            public uint dwMemoryLoad;
            public ulong ullTotalPhys;
            public ulong ullAvailPhys;
            public ulong ullTotalPageFile;
            public ulong ullAvailPageFile;
            public ulong ullTotalVirtual;
            public ulong ullAvailVirtual;
            public ulong ullAvailExtendedVirtual;
        }

        [DllImport("kernel32.dll", SetLastError = true)]
        private static extern bool GlobalMemoryStatusEx(ref MEMORYSTATUSEX lpBuffer);

        [DllImport("mpr.dll", CharSet = CharSet.Unicode)]
        private static extern int WNetGetConnectionW(string lpLocalName, StringBuilder lpRemoteName, ref int lpnLength);

        public static void Write(string profile)
        {
            Program.Log("## 0. PCの情報");
            Program.Log("  Windows: " + RegString(Registry.LocalMachine, @"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "ProductName") +
                " " + RegString(Registry.LocalMachine, @"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "DisplayVersion") +
                " (ビルド " + RegString(Registry.LocalMachine, @"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuild") + ". 22000以上ならWindows 11)");
            Program.Log("  .NET Framework Release: " + RegString(Registry.LocalMachine, @"SOFTWARE\Microsoft\NET Framework Setup\NDP\v4\Full", "Release"));
            Program.Log("  CPUのスレッド数: " + Environment.ProcessorCount + ", メモリ: " + TotalRamGb() + " (64bitプロセス: " + Environment.Is64BitProcess + ")");

            Program.Log("  ドライブ:");
            foreach (DriveInfo d in DriveInfo.GetDrives())
            {
                string line = "    " + d.Name + " " + d.DriveType;
                try { if (d.IsReady) line += " " + d.DriveFormat; } catch (Exception) { }
                if (d.DriveType == DriveType.Network)
                    line += " → " + NetworkTarget(d.Name.TrimEnd('\\'));
                Program.Log(line);
            }

            WriteWsl();
            WriteChrome();
            WriteBoxData(profile);
            Program.Log("");
        }

        // WSLへのマウントだけ接続先を出す. 社内のサーバーなどは伏せる.
        private static string NetworkTarget(string drive)
        {
            StringBuilder sb = new StringBuilder(1024);
            int len = sb.Capacity;
            int rc = WNetGetConnectionW(drive, sb, ref len);
            if (rc != 0) return "接続先不明(" + rc + ")";
            string unc = sb.ToString();
            if (unc.StartsWith(@"\\wsl", StringComparison.OrdinalIgnoreCase))
                return unc;
            return "WSL以外(接続先は伏せた)";
        }

        private static void WriteWsl()
        {
            Program.Log("  WSLのディストリ:");
            try
            {
                using (RegistryKey lxss = Registry.CurrentUser.OpenSubKey(@"Software\Microsoft\Windows\CurrentVersion\Lxss"))
                {
                    if (lxss == null)
                    {
                        Program.Log("    なし(登録が見つからない)");
                        return;
                    }
                    string def = lxss.GetValue("DefaultDistribution") as string;
                    foreach (string sub in lxss.GetSubKeyNames())
                    {
                        using (RegistryKey k = lxss.OpenSubKey(sub))
                        {
                            if (k == null) continue;
                            string name = k.GetValue("DistributionName") as string;
                            object ver = k.GetValue("Version");
                            if (name == null) continue;
                            Program.Log("    " + name + " (WSL" + (ver != null ? ver.ToString() : "?") + ")" +
                                (string.Equals(sub, def, StringComparison.OrdinalIgnoreCase) ? " ← 既定" : ""));
                        }
                    }
                }
            }
            catch (Exception ex)
            {
                Program.Log("    調べられなかった: " + ex.Message);
            }
        }

        // 既定のディストリの /home の最初のフォルダーを返す.
        public static string GuessWslHome()
        {
            try
            {
                using (RegistryKey lxss = Registry.CurrentUser.OpenSubKey(@"Software\Microsoft\Windows\CurrentVersion\Lxss"))
                {
                    if (lxss == null) return null;
                    string def = lxss.GetValue("DefaultDistribution") as string;
                    if (def == null) return null;
                    string name;
                    using (RegistryKey k = lxss.OpenSubKey(def))
                    {
                        if (k == null) return null;
                        name = k.GetValue("DistributionName") as string;
                    }
                    if (name == null) return null;
                    foreach (string prefix in new string[] { @"\\wsl.localhost\", @"\\wsl$\" })
                    {
                        string home = prefix + name + @"\home";
                        try
                        {
                            string[] users = Directory.GetDirectories(home);
                            if (users.Length > 0) return users[0];
                        }
                        catch (Exception)
                        {
                        }
                    }
                }
            }
            catch (Exception)
            {
            }
            return null;
        }

        public static string ChromePath()
        {
            foreach (RegistryKey hive in new RegistryKey[] { Registry.CurrentUser, Registry.LocalMachine })
            {
                string p = RegString(hive, @"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\chrome.exe", "");
                if (p.Length > 0 && File.Exists(p)) return p;
            }
            return null;
        }

        private static void WriteChrome()
        {
            string chrome = ChromePath();
            Program.Log("  Chrome: " + (chrome ?? "App Pathsに登録なし"));
            string userData = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), @"Google\Chrome\User Data");
            if (!Directory.Exists(userData))
            {
                Program.Log("    User Dataが見つからない");
                return;
            }
            foreach (string dir in Directory.GetDirectories(userData))
            {
                string bm = Path.Combine(dir, "Bookmarks");
                if (!File.Exists(bm)) continue;
                try
                {
                    string text = File.ReadAllText(bm, Encoding.UTF8);
                    int count = CountOccurrences(text, "\"type\": \"url\"");
                    Program.Log("    プロフィール " + Path.GetFileName(dir) + ": ブックマーク " + count + "件, " + (new FileInfo(bm).Length / 1024) + " KB");
                }
                catch (Exception ex)
                {
                    Program.Log("    プロフィール " + Path.GetFileName(dir) + ": 読めなかった(" + ex.Message + ")");
                }
            }
        }

        // BoxのWebのURLのIDからローカルのパスを引けるか(H1)の手がかり. Box Driveのデータのファイル名と大きさだけを出す.
        private static void WriteBoxData(string profile)
        {
            string local = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
            string[] candidates = new string[] { Path.Combine(local, "Box"), Path.Combine(local, "Box Sync") };
            Program.Log("  Box Driveの手元のデータ(H1の調査用. ファイル名と大きさだけ):");
            bool any = false;
            foreach (string root in candidates)
            {
                if (!Directory.Exists(root)) continue;
                any = true;
                Program.Log("    " + root);
                int shown = 0;
                ListBoxData(root, root, 0, ref shown);
            }
            if (!any) Program.Log("    見つからない(%LOCALAPPDATA%\\Box がない)");
        }

        private static void ListBoxData(string root, string dir, int depth, ref int shown)
        {
            if (depth > 3 || shown >= 150) return;
            try
            {
                foreach (string f in Directory.GetFiles(dir))
                {
                    if (shown >= 150) { Program.Log("      ...(多いので省略)"); return; }
                    string rel = f.Substring(root.Length + 1);
                    if (rel.EndsWith(".log", StringComparison.OrdinalIgnoreCase) || rel.IndexOf("\\logs\\", StringComparison.OrdinalIgnoreCase) >= 0)
                        continue;
                    long size = 0;
                    try { size = new FileInfo(f).Length; } catch (Exception) { }
                    Program.Log("      " + rel + "  " + (size / 1024) + " KB" + (IsSqlite(f) ? "  [SQLite]" : ""));
                    shown++;
                }
                foreach (string d in Directory.GetDirectories(dir))
                    ListBoxData(root, d, depth + 1, ref shown);
            }
            catch (Exception)
            {
            }
        }

        private static bool IsSqlite(string path)
        {
            try
            {
                using (FileStream fs = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
                {
                    byte[] head = new byte[16];
                    if (fs.Read(head, 0, 16) < 16) return false;
                    return Encoding.ASCII.GetString(head, 0, 15) == "SQLite format 3";
                }
            }
            catch (Exception)
            {
                return false;
            }
        }

        private static int CountOccurrences(string text, string needle)
        {
            int count = 0, pos = 0;
            while ((pos = text.IndexOf(needle, pos, StringComparison.Ordinal)) >= 0)
            {
                count++;
                pos += needle.Length;
            }
            return count;
        }

        private static string RegString(RegistryKey hive, string path, string name)
        {
            try
            {
                using (RegistryKey k = hive.OpenSubKey(path))
                {
                    if (k == null) return "";
                    object v = k.GetValue(name);
                    return v != null ? v.ToString() : "";
                }
            }
            catch (Exception)
            {
                return "";
            }
        }

        private static string TotalRamGb()
        {
            MEMORYSTATUSEX m = new MEMORYSTATUSEX();
            m.dwLength = (uint)Marshal.SizeOf(typeof(MEMORYSTATUSEX));
            if (!GlobalMemoryStatusEx(ref m)) return "不明";
            return (m.ullTotalPhys / 1024.0 / 1024 / 1024).ToString("F1") + " GB";
        }
    }
}
