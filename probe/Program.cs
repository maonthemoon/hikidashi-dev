using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Text;
using System.Threading;

namespace HikidashiProbe
{
    // HikidashiのPoC用の計測ツール. C# 5で書く(csc.exe 4.x用).
    // 索引を作る時間と件数, メモリ, 検索の速さ, Boxの性質, ChatGPTの?q=を確かめ, 結果をreport_*.txtに書く.
    // レポートにはファイル名やフォルダー名を書かない(件数と時間だけ). ユーザーフォルダーのパスは%USERPROFILE%に置き換える.
    internal static class Program
    {
        private static readonly StringBuilder Report = new StringBuilder();
        private static string profilePath = "";

        internal static void Log(string s)
        {
            if (profilePath.Length > 0)
                s = s.Replace(profilePath, "%USERPROFILE%");
            Console.WriteLine(s);
            Report.AppendLine(s);
        }

        private static int Main(string[] args)
        {
            try { Console.OutputEncoding = Encoding.UTF8; } catch (Exception) { }

            Options opt = Options.Parse(args);
            profilePath = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
            string box = opt.Box ?? Path.Combine(profilePath, "Box");

            Console.WriteLine("Hikidashi PoC 計測ツール");
            Console.WriteLine("ユーザーフォルダー, Box, WSLのファイルを数えて時間を測り, 検索の速さを確かめます.");
            Console.WriteLine("ファイルの中身は読みません. レポートには件数と時間だけを書きます(ファイル名は書きません).");
            Console.WriteLine("1つの場所につき最大" + opt.Minutes + "分で打ち切ります. 途中でやめるときはこの窓を閉じてください.");
            Console.WriteLine();
            Console.WriteLine("Enterで始めます.");
            Console.ReadLine();

            Log("# Hikidashi PoC レポート v" + typeof(Program).Assembly.GetName().Version.ToString(3));
            Log("日時: " + DateTime.Now.ToString("yyyy-MM-dd HH:mm:ss"));
            Log("");

            EnvInfo.Write(profilePath);

            TimeSpan limit = TimeSpan.FromMinutes(opt.Minutes);
            NameIndex index = new NameIndex();
            List<ScanResult> results = new List<ScanResult>();

            GC.Collect();
            long gcBefore = GC.GetTotalMemory(true);
            long privBefore = Process.GetCurrentProcess().PrivateMemorySize64;

            Log("## 1. 走査(1回目)");
            List<string> profileExcludes = new List<string>();
            profileExcludes.Add(Path.Combine(profilePath, "AppData"));
            profileExcludes.Add(box);
            results.Add(Scanner.Scan("ユーザーフォルダー(AppDataとBoxを除く)", profilePath, profileExcludes, index, limit));

            if (opt.NoBox)
                Log("[Box] スキップ(--no-box)");
            else if (Directory.Exists(box))
                results.Add(Scanner.Scan("Box", box, null, index, limit));
            else
                Log("[Box] 見つからない: " + box + " (場所が違うときは --box <パス> で指定)");

            string wsl = opt.NoWsl ? null : (opt.Wsl ?? EnvInfo.GuessWslHome());
            if (opt.NoWsl)
                Log("[WSL] スキップ(--no-wsl)");
            else if (wsl != null && Directory.Exists(wsl))
                results.Add(Scanner.Scan("WSLのホーム(Windowsから)", wsl, null, index, limit));
            else
                Log("[WSL] ホームが見つからない(場所が違うときは --wsl <パス> で指定)");

            Log("## 2. 走査(2回目. 1回目が3分以内だった場所だけ. キャッシュが効いた状態の速さ)");
            foreach (ScanResult r in results.ToArray())
            {
                if (r.TimedOut || r.Seconds > 180)
                {
                    Log("[" + r.Label + "] 2回目は省略(1回目が長かったため)");
                    continue;
                }
                List<string> ex = r.Root == profilePath ? profileExcludes : null;
                Scanner.Scan(r.Label + " 2回目", r.Root, ex, null, limit);
            }

            GC.Collect();
            long gcAfter = GC.GetTotalMemory(true);
            long privAfter = Process.GetCurrentProcess().PrivateMemorySize64;
            Log("## 3. 索引のメモリ(名前と親の番号だけを持つ素朴な形)");
            Log("  件数: " + index.Count.ToString("N0"));
            Log("  .NETのヒープ: " + Mb(gcAfter - gcBefore) + " 増えた (合計 " + Mb(gcAfter) + ")");
            Log("  プロセスのプライベートメモリ: " + Mb(privBefore) + " → " + Mb(privAfter));
            Log("");

            SearchBench.Run(index);

            if (!opt.NoBox && Directory.Exists(box))
                BoxWatchTest(box);
            ChatGptTest();

            SaveReport();
            Console.WriteLine();
            Console.WriteLine("Enterで閉じます.");
            Console.ReadLine();
            return 0;
        }

        internal static string Mb(long bytes)
        {
            return (bytes / 1024.0 / 1024.0).ToString("F1") + " MB";
        }

        // Boxの中の変更をFileSystemWatcherで受け取れるか(D6).
        private static void BoxWatchTest(string box)
        {
            Log("## 5. Boxの変更監視テスト(D6)");
            Console.WriteLine();
            Console.WriteLine("Boxの中の変更を, 監視で受け取れるかを確かめます.");
            Console.WriteLine("始めるならEnter, 飛ばすなら s を入力してEnter.");
            string ans = (Console.ReadLine() ?? "").Trim().ToLowerInvariant();
            if (ans == "s")
            {
                Log("  飛ばした");
                Log("");
                return;
            }

            int created = 0, changed = 0, renamed = 0, deleted = 0, errors = 0;
            try
            {
                using (FileSystemWatcher w = new FileSystemWatcher(box))
                {
                    w.IncludeSubdirectories = true;
                    w.InternalBufferSize = 64 * 1024;
                    w.NotifyFilter = NotifyFilters.FileName | NotifyFilters.DirectoryName | NotifyFilters.LastWrite;
                    w.Created += delegate { Interlocked.Increment(ref created); };
                    w.Changed += delegate { Interlocked.Increment(ref changed); };
                    w.Renamed += delegate { Interlocked.Increment(ref renamed); };
                    w.Deleted += delegate { Interlocked.Increment(ref deleted); };
                    w.Error += delegate { Interlocked.Increment(ref errors); };
                    w.EnableRaisingEvents = true;

                    Console.WriteLine("監視を始めました. Explorerで, Boxの中のどれかのファイルの名前を変えてください");
                    Console.WriteLine("(変えたあとは元に戻してかまいません). 終わったらEnterを押してください.");
                    Console.ReadLine();
                    Thread.Sleep(3000);
                }
                Log("  通知の数: 作成 " + created + ", 変更 " + changed + ", 名前の変更 " + renamed + ", 削除 " + deleted + ", エラー " + errors);
                Log("  " + (created + changed + renamed + deleted > 0 ? "→ 通知は来た" : "→ 通知は来なかった"));
            }
            catch (Exception ex)
            {
                Log("  監視を始められなかった: " + ex.GetType().Name + ": " + ex.Message);
            }
            Log("");
        }

        // chatgpt.com/?q= で質問が自動で送信されるか(F2).
        private static void ChatGptTest()
        {
            Log("## 6. ChatGPTのテスト(F2)");
            Console.WriteLine();
            Console.WriteLine("Chromeの新しい窓でChatGPTを開き, 質問が自動で送信されるかを確かめます.");
            Console.WriteLine("(会社の契約のアカウントで確かめたいので, 会社PCではぜひ試してください)");
            Console.WriteLine("開くなら y を入力してEnter, 飛ばすならそのままEnter.");
            string ans = (Console.ReadLine() ?? "").Trim().ToLowerInvariant();
            if (ans != "y")
            {
                Log("  飛ばした");
                Log("");
                return;
            }

            string url = "https://chatgpt.com/?q=" + Uri.EscapeDataString("Hikidashiのテストです. 「OK」とだけ返してください.");
            try
            {
                string chrome = EnvInfo.ChromePath();
                ProcessStartInfo psi = new ProcessStartInfo(chrome ?? "chrome.exe", "--new-window \"" + url + "\"");
                psi.UseShellExecute = true;
                Process.Start(psi);
            }
            catch (Exception ex)
            {
                Log("  Chromeを開けなかった: " + ex.Message);
                Log("");
                return;
            }

            Console.WriteLine("どうなりましたか?");
            Console.WriteLine("  1: 自動で送信され, 回答が始まった");
            Console.WriteLine("  2: 入力欄に質問が入っただけ(送信されなかった)");
            Console.WriteLine("  3: ChatGPTは開いたが, 入力欄は空だった");
            Console.WriteLine("  4: そのほか(ログイン画面になった, など)");
            string r = (Console.ReadLine() ?? "").Trim();
            string text;
            switch (r)
            {
                case "1": text = "自動で送信された"; break;
                case "2": text = "入力欄に入っただけ"; break;
                case "3": text = "入力欄は空だった"; break;
                case "4": text = "そのほか"; break;
                default: text = "回答なし(" + r + ")"; break;
            }
            Log("  結果: " + text);
            Log("");
        }

        private static void SaveReport()
        {
            string name = "report_" + DateTime.Now.ToString("yyyyMMdd_HHmmss") + ".txt";
            string[] dirs = new string[]
            {
                AppDomain.CurrentDomain.BaseDirectory,
                Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory)
            };
            foreach (string dir in dirs)
            {
                try
                {
                    string path = Path.Combine(dir, name);
                    File.WriteAllText(path, Report.ToString(), new UTF8Encoding(true));
                    Console.WriteLine();
                    Console.WriteLine("レポートを保存しました: " + path);
                    Console.WriteLine("この中身をそのまま貼り付けて送ってください.");
                    return;
                }
                catch (Exception)
                {
                }
            }
            Console.WriteLine("レポートを保存できませんでした. 上の画面の内容をコピーして送ってください.");
        }
    }

    internal sealed class Options
    {
        public string Box;
        public string Wsl;
        public int Minutes = 10;
        public bool NoBox;
        public bool NoWsl;

        public static Options Parse(string[] args)
        {
            Options o = new Options();
            for (int i = 0; i < args.Length; i++)
            {
                string a = args[i];
                string next = i + 1 < args.Length ? args[i + 1] : null;
                if (a == "--box" && next != null) { o.Box = next.TrimEnd('\\'); i++; }
                else if (a == "--wsl" && next != null) { o.Wsl = next.TrimEnd('\\'); i++; }
                else if (a == "--minutes" && next != null) { int m; if (int.TryParse(next, out m) && m > 0) o.Minutes = m; i++; }
                else if (a == "--no-box") o.NoBox = true;
                else if (a == "--no-wsl") o.NoWsl = true;
            }
            return o;
        }
    }
}
