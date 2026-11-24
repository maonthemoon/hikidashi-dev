# HANDOFF: Hikidashi(Windows向けランチャー)

最終更新: 2026-11-24

新しいセッションでは, まずこのファイルだけを読む(短く保つ). 詳しい記録は`docs/handoff/`にあり, 必要なときに番号や語で`grep`して, その部分だけ読む.

| 知りたいこと | 場所 |
|---|---|
| 仕様(何を押すと何が起きるか) | `SPEC.md`(正本) |
| 決定の番号(A1, K22など)と経緯, 前提, 仮に決めて作ったところ | `docs/handoff/決定事項.md` |
| Windowsでの確認の結果と直した経過 | `docs/handoff/確認の記録.md` |
| セッションごとの記録 | `docs/handoff/会話の記録.md` |
| 検討のメモ, PoC, READMEとマニュアルの構成, 配る準備 | `docs/01_`〜`04_` |

## 書き方の決まり
- このファイルには「今の状態」と「次にやること」だけを書き, 6KBほどに収める. 済んだことは`docs/handoff/確認の記録.md`の終わりに移す.
- 決定は`docs/handoff/決定事項.md`の3章の表に1行足し, 仕様が変わったら`SPEC.md`, `README.md`, マニュアル(`docs/manual-src/index.html`)も直す.
- セッションの終わりに`docs/handoff/会話の記録.md`に1行足す.

## 作り方(Raspberry Pi)
- テスト, マニュアル, exe: `./tools/build-exe.sh`(`cargo test`→`docs/index.html`→`x86_64-pc-windows-gnu`でビルド→`bin/Hikidashi.exe`). exeはcommitしてpushする(K10).
- 確認のページ: 元`docs/checkN-src/index.html`を`uv run ~/.claude/skills/anthropic-html/scripts/build_html.py`で1ファイルにし, CSSのコメントの他社名を消して(`tools/build-manual.sh`と同じ処理), `Artifact`で出す(出し直すときは同じファイル. 新しいセッションでは先に`read`). 試す文はコピーボタンで渡し, PCの切り替えは付けない.
- クレートは`windows`, `serde`, `toml`, `serde_json`, `rusqlite`(bundled)だけ. `windows`の機能を足すのはよい.

## 今の状態と次にやること(2026-11-24夜)
- **確認は会社PCだけ**(自宅のPCは対象外. ユーザーの指示). 会社PCでは`git pull`して`bin\Hikidashi.exe`をもう一度起動すれば更新される. 確認のページにPCの切り替えは付けない. 試す文はコピーボタンで渡す(メモリ`check-page-steps`).
- **待っているもの**: (0) Tabのメニューの整理 https://claude.ai/artifact/6mCZqMxAXPu6FX5YvW8esK (元`docs/ask10-src/index.html`, 出力`docs/ask10.html`. 項目×アプリ/ファイル/フォルダーの表)の「回答をコピー」. 来たらK24(Q1〜Q5は決定済み. `c `ですぐ書く窓, 書く窓の上にChatGPTの帯, `w `をWSLにして`w `のときに読み直す, 窓の検索を消す, 設定とトレイの日本語)とまとめて作る. (1) P5の再確認: `%APPDATA%\hiki`を貼り, `→`を何回か押しても`%APPDATA%\Hikidashi\`のまま(`Hikidashi`が重ならない). 2026-11-24に直してpush済み. (2) 最初の確認(J9) https://claude.ai/artifact/SJnVAT4q5KRQydtNPUhN2A をそのとき試したブラウザーで開いて「結果をコピー」(どの項目が未確認かを出すため).
- **済んだもの**: 確認8(K23. Enterのキー, パスの補完, ブックマークとfavicon)は15件OK. 長い質問(K22)は確認が全部通った. Box(K18, K20), ChatGPTの自動のEnter, 「〜で開く」, WezTermの件も通っている.
- **今は不要と言われたもの**: 書く窓の整え直しの速さ(50字で50〜60ms. 遅さは感じないとのこと). バッククォートを打たずにコードを書く工夫(「何もしない」).
- **返事待ちの提案**: 新しいファイルを一覧に足すのを差分にする件(`docs/handoff/確認の記録.md`の経過の7.).

