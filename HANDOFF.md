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
- **確認は私用PCで試す段階**(2026-11-24夜のユーザーの指示: 会社PCでのデバッグはいったん終わり). 私用PC(自宅のPC)にはgitがないので, GitHubのページから`bin/Hikidashi.exe`を落として起動する(プロパティで「許可する」). 動いているものは起動し直せば置き換わる. 確認のページにPCの切り替えは付けない. 試す文はコピーボタンで渡す(メモリ`check-page-steps`).
- **待っているもの**: (1) 入力の途中で固まる件(K29). 会社PCのログで, 原因はショートカットのアイコンを画面のスレッドで読んでいたこと(0.6〜2秒)と分かり, 裏のスレッドで読むようにした. まだ`ui: no response`が出るか(別の原因があるか)を見てもらう. (1b) まだWindowsで見ていないもの: アプリの一覧のノイズを減らしたこと(K30. スタートアップ, 説明書, Webリンク, インストーラーが消え, デスクトップのアプリが出るか. `hikidashi.log`の`apps list:`で見られる), ChatGPTのEnterの押し直し(K27), Box・WSLのページ(K26), 保存しても閉じない設定画面(K28). 会社PCでは「一旦OK」. (2) 最初の確認(J9) https://claude.ai/artifact/SJnVAT4q5KRQydtNPUhN2A をそのとき試したブラウザーで開いて「結果をコピー」(どの項目が未確認かを出すため).
- **済んだもの**: 確認8(K23. Enterのキー, パスの補完, ブックマークとfavicon)は15件OK. K24(ChatGPTのモード, WSL, 窓の検索の削除, 設定の日本語, Tabのメニュー)は作ってpush済み. 確認9は16件OK. 長い質問(K22)は確認が全部通った. Box(K18, K20), ChatGPTの自動のEnter, 「〜で開く」, WezTermの件も通っている.
- **今は不要と言われたもの**: 書く窓の整え直しの速さ(50字で50〜60ms. 遅さは感じないとのこと). バッククォートを打たずにコードを書く工夫(「何もしない」).
- **返事待ちの提案**: 新しいファイルを一覧に足すのを差分にする件(`docs/handoff/確認の記録.md`の経過の7.).

