# 必ず入っている名前の一覧

`gen_files.py`が乱数に関係なく毎回同じパスと更新日時で入れる名前と, `world.toml`の項目. 基準の`now`は2026-12-01 09:00 JST(UNIX秒 1796083200). 更新日時は`now`から何日前か. 乱数で作る名前は`pac`, `report`, `b0_`, `限定`を含まない(ただし`b1_`, `b2_`, `a0_`などの記号つきの名前, 全角英数の名前, 英語の名前は混ざる). 書き換えるときは`gen_files.py`の`FIXED_*`とこの表を一緒に直す.

## アプリ(world.toml, 43件)
| 名前 | 別名(keys) |
|---|---|
| Excel | excel, xlsx, 表計算 |
| PowerPoint | powerpnt, pptx, スライド, ppt |
| Word | winword, docx |
| Outlook | outlook, メール |
| Microsoft Teams | teams |
| メモ帳 | notepad |
| 電卓 | calc, calculator |
| ペイント | mspaint, paint |
| Visual Studio Code | code, vscode, vsc |
| Google Chrome / Microsoft Edge / エクスプローラー / タスクマネージャー / コマンドプロンプト / Windows PowerShell / Slack / Zoom / Adobe Acrobat / 7-Zip ほか | `world.toml`を見る |

アプリの別名(`[alias]`): `ppt`→PowerPoint, `xl`→Excel, `vs`→Visual Studio Code, `np`→メモ帳, `tm`→タスクマネージャー.

## ブックマーク(world.toml, 30件)
Google, GitHub(`gh`), Wikipedia(`wiki`), 天気予報(`weather`), Google翻訳(`translate`), DeepL翻訳, YouTube, Gmail, Amazon, Qiita, Stack Overflow ほか. 一覧は`world.toml`を見る.

## エイリアス(自作コマンド. world.toml)
| 名前 | 種類 | 指す先 |
|---|---|---|
| `b0_pac` | フォルダー | `D:\work\b0_pac` |
| `mitsumori`(表示名`見積_v3(エイリアス)`) | ファイル | `D:\work\見積\見積_v3.xlsx` |
| `houkoku` | ファイル | `D:\work\報告書.pdf` |

## コマンド(world.toml)
| 名前 | 種類 | 内容 |
|---|---|---|
| `gs` | url, `{q}`(続きが必須) | `https://www.google.com/search?q={q}` |
| `repos` | url, `{q?}`(空でも開く) | `https://github.com/search?q=admin%3A%40me+{q?}` |
| `ping` | run, `{q}` | `ping {q}` |

## フォルダー(user.txt)
| 名前 | パス | 更新 |
|---|---|---|
| b0_pac | `D:\work\b0_pac\` | 30日前 |
| b0_pack | `D:\work\b0_pack\` | 31日前 |
| b0 | `D:\work\b0\` | 32日前 |
| PAC_tools | `D:\work\PAC_tools\` | 10日前 |
| 定例会議 | `D:\work\定例会議\` | 5日前 |
| 見積 | `D:\work\見積\` | 3日前 |
| reports | `D:\work\reports\` | 1日前 |
| archive | `D:\work\archive\` | 400日前 |

## ファイル(user.txt)
| 名前 | パス | 更新 |
|---|---|---|
| 定例会議_20261124.xlsx | `D:\work\定例会議\` | 7日前 |
| 定例会議_20261201.xlsx(新しい) | `D:\work\定例会議\` | 1時間前 |
| 見積_v2.xlsx | `D:\work\見積\` | 20日前 |
| 見積_v3.xlsx | `D:\work\見積\` | 3日前 |
| 見積_v3.xlsx(同名. 古い) | `C:\Users\user\Documents\` | 90日前 |
| 報告書.pdf | `D:\work\` | 14日前 |
| 議事録_kaigi.docx | `D:\work\` | 4日前 |
| pac_manual.pdf(先頭が`pac`) | `D:\work\` | 12日前 |
| spec_for_pac.docx(途中に`pac`) | `D:\work\` | 15日前 |
| PAC_tools\readme.txt | `D:\work\PAC_tools\` | 10日前 |
| ＰＡＣ資料.pptx(全角) | `D:\work\` | 40日前 |

紛らわしい組: フォルダー`b0_pac`と`b0_pack`と`b0`(名前が前方一致で重なる). `b0_pac`はエイリアスの名前でもある(フォルダーの行と重複して出るかを見る).

## 学習の検証用(user.txt)
- `D:\work\reports\report_001.txt`〜`report_120.txt`: `report`で120件が同じ点数で当たる. 更新日時は`report_001`が8時間前, `report_N`が(6N+2)時間前(`report_120`は約30日前).
- `D:\work\archive\old_weekly_status_report_memo.txt`: `report`が名前の途中にあり, 一致の点数が低い1件(400日前). 学習で上位に上げる確認に使う.

## Boxにだけある名前(box.txt, 90,000行)
| 名前 | パス | 更新 |
|---|---|---|
| Box限定_予算表.xlsx | `C:\Users\user\Box\` | 2日前 |
| Box限定_契約書.pdf | `C:\Users\user\Box\` | 6日前 |
| Box限定_議事録.docx | `C:\Users\user\Box\共有\` | 9日前 |
| 共有(フォルダー) | `C:\Users\user\Box\共有\` | 9日前 |

## WSLにだけある名前(wsl.txt, 500行ほど)
| 名前 | パス | 更新 |
|---|---|---|
| wsl_only_notes.md | `\\wsl.localhost\Ubuntu\home\user\` | 3日前 |
| WSL限定_メモ.txt | `\\wsl.localhost\Ubuntu\home\user\` | 8日前 |
| wsl_only_tool(フォルダー) | `\\wsl.localhost\Ubuntu\home\user\projects\` | 8日前 |
