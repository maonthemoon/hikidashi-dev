using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.Diagnostics;
using System.Threading;
using System.Threading.Tasks;

namespace HikidashiProbe
{
    // 1文字ごとの検索にかかる時間を測る(I6の「入力→結果30ms以内」).
    // 一致は「飛び飛びでもよい」あいまい一致(B2)の土台になる部分列の判定. 名前だけを対象にする(D5).
    internal static class SearchBench
    {
        private static readonly string[] Queries = new string[]
        {
            "a", "ka", "kai", "kaigi", "xlsx", "pwpt", "2026", "readme", "会議", "資料"
        };

        public static void Run(NameIndex index)
        {
            Program.Log("## 4. 検索の速さ(名前のあいまい一致. 中央値, 5回)");
            int n = index.Count;
            if (n == 0)
            {
                Program.Log("  索引が空なので省略");
                Program.Log("");
                return;
            }

            long gcBefore = GC.GetTotalMemory(true);
            Stopwatch sw = Stopwatch.StartNew();
            string[] lower = new string[n];
            ulong[] masks = new ulong[n];
            for (int i = 0; i < n; i++)
            {
                lower[i] = index.Names[i].ToLowerInvariant();
                masks[i] = Mask(lower[i]);
            }
            sw.Stop();
            long gcAfter = GC.GetTotalMemory(true);
            Program.Log("  前処理(小文字化と文字のふるい): " + sw.ElapsedMilliseconds + " ms, メモリ +" + Program.Mb(gcAfter - gcBefore));
            Program.Log("  CPUのスレッド数: " + Environment.ProcessorCount);
            Program.Log("  入力       一致した件数   素朴(1スレッド)   ふるい付き(1スレッド)   ふるい付き(並列)");

            foreach (string q0 in Queries)
            {
                string q = q0.ToLowerInvariant();
                ulong qm = Mask(q);
                int count = CountMasked(lower, masks, q, qm);
                double naive = Median(delegate { CountNaive(lower, q); });
                double masked = Median(delegate { CountMasked(lower, masks, q, qm); });
                double par = Median(delegate { CountParallel(lower, masks, q, qm); });
                Program.Log(string.Format("  {0,-8} {1,12:N0}   {2,10:F1} ms   {3,14:F1} ms   {4,12:F1} ms", q0, count, naive, masked, par));
            }
            Program.Log("");
            GC.KeepAlive(lower);
            GC.KeepAlive(masks);
        }

        private static ulong Mask(string s)
        {
            ulong m = 0;
            for (int i = 0; i < s.Length; i++)
                m |= 1UL << (s[i] & 63);
            return m;
        }

        private static bool IsSubsequence(string q, string s)
        {
            int j = 0;
            for (int i = 0; i < s.Length && j < q.Length; i++)
                if (s[i] == q[j]) j++;
            return j == q.Length;
        }

        private static int CountNaive(string[] lower, string q)
        {
            int c = 0;
            for (int i = 0; i < lower.Length; i++)
                if (IsSubsequence(q, lower[i])) c++;
            return c;
        }

        private static int CountMasked(string[] lower, ulong[] masks, string q, ulong qm)
        {
            int c = 0;
            for (int i = 0; i < lower.Length; i++)
                if ((masks[i] & qm) == qm && IsSubsequence(q, lower[i])) c++;
            return c;
        }

        private static int CountParallel(string[] lower, ulong[] masks, string q, ulong qm)
        {
            int total = 0;
            int chunk = Math.Max(1024, lower.Length / (Environment.ProcessorCount * 4));
            Parallel.ForEach(Partitioner.Create(0, lower.Length, chunk), delegate(Tuple<int, int> range)
            {
                int c = 0;
                for (int i = range.Item1; i < range.Item2; i++)
                    if ((masks[i] & qm) == qm && IsSubsequence(q, lower[i])) c++;
                Interlocked.Add(ref total, c);
            });
            return total;
        }

        private static double Median(Action action)
        {
            action(); // 1回目はJITなどを含むので捨てる
            List<double> times = new List<double>();
            for (int i = 0; i < 5; i++)
            {
                Stopwatch sw = Stopwatch.StartNew();
                action();
                times.Add(sw.Elapsed.TotalMilliseconds);
            }
            times.Sort();
            return times[times.Count / 2];
        }
    }
}
