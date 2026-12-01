#!/usr/bin/env python3
"""検索の検証用に, 作り物のファイル一覧(user.txt, box.txt, wsl.txt)を作る.

使い方: uv run dev/tests/search/gen_files.py
乱数の種を固定しているので, 毎回同じものができる. 書式は1行1項目で,
`パス<TAB>更新日時(UNIX秒)`. フォルダーは末尾が`\\`.
項目で使う名前(FIXED_*)は乱数に関係なく毎回同じパスと更新日時で入れる.
`names.md`の表と合わせること.
"""
import random
from pathlib import Path

NOW = 1796083200  # world.tomlのnow(2026-12-01 09:00 JST)
H, D = 3600, 86400
OUT = Path(__file__).resolve().parent
SEED = 20261201

# (パス, nowからの秒数)
FIXED_USER = [
    (r"D:\work\b0_pac" + "\\", 30 * D),
    (r"D:\work\b0_pack" + "\\", 31 * D),
    (r"D:\work\b0" + "\\", 32 * D),
    (r"D:\work\PAC_tools" + "\\", 10 * D),
    (r"D:\work\PAC_tools\readme.txt", 10 * D),
    (r"D:\work\定例会議" + "\\", 5 * D),
    (r"D:\work\定例会議\定例会議_20261124.xlsx", 7 * D),
    (r"D:\work\定例会議\定例会議_20261201.xlsx", 1 * H),
    (r"D:\work\見積" + "\\", 3 * D),
    (r"D:\work\見積\見積_v2.xlsx", 20 * D),
    (r"D:\work\見積\見積_v3.xlsx", 3 * D),
    (r"C:\Users\user\Documents\見積_v3.xlsx", 90 * D),
    (r"D:\work\報告書.pdf", 14 * D),
    (r"D:\work\議事録_kaigi.docx", 4 * D),
    (r"D:\work\pac_manual.pdf", 12 * D),
    (r"D:\work\spec_for_pac.docx", 15 * D),
    (r"D:\work\ＰＡＣ資料.pptx", 40 * D),
    (r"D:\work\reports" + "\\", 1 * D),
    (r"D:\work\archive" + "\\", 400 * D),
    (r"D:\work\archive\old_weekly_status_report_memo.txt", 400 * D),
    # 英語とカタカナ・漢字(K96)
    (r"D:\work\フロアプラン.pdf", 6 * D),
    (r"D:\work\floorplan_v2.pdf", 8 * D),
    (r"D:\work\appendix_a.xlsx", 5 * D),
    (r"D:\work\spec_appendix.docx", 5 * D),
    (r"D:\work\アペンディックス一覧.xlsx", 5 * D),
    (r"D:\work\別紙アペンディックス.xlsx", 5 * D),
    (r"D:\work\付録一覧.xlsx", 5 * D),
]
# report_001.txt〜report_120.txt: 同じ語で何十件も当たる群(学習の検証用)
FIXED_USER += [(r"D:\work\reports\report_%03d.txt" % i, (i * 6 + 2) * H) for i in range(1, 121)]

FIXED_BOX = [
    (r"C:\Users\user\Box\Box限定_予算表.xlsx", 2 * D),
    (r"C:\Users\user\Box\Box限定_契約書.pdf", 6 * D),
    (r"C:\Users\user\Box\共有\Box限定_議事録.docx", 9 * D),
    (r"C:\Users\user\Box\共有" + "\\", 9 * D),
]
FIXED_WSL = [
    (r"\\wsl.localhost\Ubuntu\home\user\wsl_only_notes.md", 3 * D),
    (r"\\wsl.localhost\Ubuntu\home\user\WSL限定_メモ.txt", 8 * D),
    (r"\\wsl.localhost\Ubuntu\home\user\projects\wsl_only_tool" + "\\", 8 * D),
]

# 乱数で作る名前に使わない語(項目で使う名前とぶつからないようにする)
RESERVED = ("pac", "report", "b0_", "限定")

TOPICS = ["見積", "議事録", "定例会議", "報告書", "仕様書", "請求書", "手順書", "納品書", "契約書", "企画書",
          "進捗", "予算表", "売上", "顧客リスト", "スケジュール", "設計書", "試験結果", "検査表", "発注書", "稟議書"]
SUFFIX = ["", "", "_確認用", "_最終", "_修正", "_社内", "_案", "_コピー", "(1)", "_提出用"]
EN = ["budget", "invoice", "meeting_notes", "schedule", "design", "summary", "overview", "readme", "todo",
      "release_notes", "manual", "proposal", "roadmap", "spec", "memo", "minutes", "sales", "survey"]
WIDE = ["ＡＢＣ資料", "ＸＹＺ計画", "ＰＬＡＮ", "Ｔｅｓｔ", "テスト１２３", "ＦＹ２６予算", "Ａ案", "ＡＰＩ仕様"]
SYM = ["b1_", "b2_", "b3_", "a0_", "x1_", "b0_work_", "_", "~$", "#"]
EXTS = [".xlsx", ".docx", ".pptx", ".pdf", ".txt", ".csv", ".png", ".zip"]
EXT_W = [20, 14, 10, 20, 10, 8, 10, 8]
DIRS = ["案件", "営業", "開発", "総務", "経理", "企画", "管理", "共有", "作業", "資料", "archive", "docs", "tmp", "old", "images", "data"]


def clean(name: str) -> bool:
    low = name.lower()
    return not any(r in low for r in RESERVED)


def random_name(rng: random.Random) -> str:
    kind = rng.random()
    if kind < 0.55:
        base = rng.choice(TOPICS)
        date = rng.choice(["", "", "_%d%02d%02d", "_%d-%02d-%02d", "_%d年%d月"])
        if date:
            y, m, d = rng.choice([2024, 2025, 2026]), rng.randint(1, 12), rng.randint(1, 28)
            date = date % ((y, m, d) if date.count("%") == 3 else (y, m))
        ver = rng.choice(["", "", "", "_v%d" % rng.randint(1, 5), "_r%d" % rng.randint(1, 5), "_ver%d" % rng.randint(1, 3)])
        base = base + date + ver + rng.choice(SUFFIX)
    elif kind < 0.75:
        base = rng.choice(EN) + rng.choice(["", "_%d" % rng.randint(1, 99), "_v%d" % rng.randint(1, 4), "_2026", "_final"])
    elif kind < 0.85:
        base = rng.choice(WIDE) + rng.choice(["", "_v%d" % rng.randint(1, 3), "_%d" % rng.randint(1, 9)])
    else:
        base = rng.choice(SYM) + rng.choice(TOPICS + EN) + rng.choice(["", "_%d" % rng.randint(1, 9)])
    return base + rng.choices(EXTS, EXT_W)[0]


def random_time(rng: random.Random) -> int:
    # 1時間前〜3年前. 新しいものが多くなるよう, 指数で偏らせる
    span = 3 * 365 * D - H
    return NOW - H - int(span * rng.random() ** 2)


def build(rng, roots, count, fixed, nsub):
    items = dict(fixed)  # パス -> 更新日時(nowからの秒数)
    fixed_paths = {p.lower() for p, _ in fixed}
    dirs = []
    for root in roots:
        dirs.append(root)
        for _ in range(nsub):
            parts = [rng.choice(DIRS) for _ in range(rng.randint(1, 3))]
            d = root + "\\".join(parts) + "\\"
            dirs.append(d)
    # フォルダー行(固定の名前とぶつかる語は避ける)
    for d in dirs:
        if clean(d) and d.lower() not in fixed_paths:
            items.setdefault(d, NOW - random_time(rng))
    seen = {p.lower() for p in items}
    while len(items) < count:
        path = rng.choice(dirs) + random_name(rng)
        key = path.lower()
        if key in seen or not clean(path.rsplit("\\", 1)[-1]):
            continue
        seen.add(key)
        items[path] = NOW - random_time(rng)
    return items


def write(name, items, rng, with_time=True):
    # 並びも乱数で決める(固定の種なので毎回同じ)
    # BoxとWSLの索引は本体でも更新日時を持たない(SPEC 6.12)ので, 日時を書かない
    lines = ["%s\t%d" % (p, NOW - ago) if with_time else p for p, ago in items.items()]
    rng.shuffle(lines)
    (OUT / name).write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
    print(name, len(lines))


def main():
    rng = random.Random(SEED)
    user = build(rng, [r"C:\Users\user\Documents" + "\\", r"D:\work" + "\\", r"C:\Users\user\Desktop" + "\\"], 5000, FIXED_USER, 80)
    box = build(rng, [r"C:\Users\user\Box" + "\\"], 90000, FIXED_BOX, 1500)
    wsl = build(rng, [r"\\wsl.localhost\Ubuntu\home\user" + "\\"], 500, FIXED_WSL, 30)
    write("user.txt", user, rng)
    write("box.txt", box, rng, with_time=False)
    write("wsl.txt", wsl, rng, with_time=False)


if __name__ == "__main__":
    main()
