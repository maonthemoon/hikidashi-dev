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

## 今の状態と次にやること(2026-11-24夜の終わり)
- **配る準備の2.と3.を作った(K33)**: 辞書はexeから外し, 初回に取ってくる(`crates/app/src/win/dict.rs`, `net.rs`). exeは約4MB. `--remap-path-prefix`(`tools/build-exe.sh`), `LICENSE`, `THIRD-PARTY-NOTICES.txt`(`uv run tools/make-notices.py`), バージョン情報(`build.rs`). 名前の重なりは問題なし. **Windowsでは未確認**: 特に会社のプロキシ越しに辞書が取れるか(`hikidashi.log`の`dictionary:`の行, `:stats`のDictionaryが約147,000か, `kaigi`で会議が出るか). 確認は配る準備をまとめて終えてから一度に行う.
- **次は4.から(一気に行う. 始める前にユーザーに確認)**: GitHubの今のリポジトリを`hikidashi-dev`に改名し, 開発用の文書を`dev/`に分け, 公開用の`hikidashi`を新しい履歴で作る. 続けてActions, README, 公開(`docs/04_配る準備.md`の4章).
- **配る準備(K31)**: wakudoriと同じ形に整理する(`docs/04_配る準備.md`の4章). 1.〜3.は済み. wakudoriもexeを`bin\Wakudori.exe`に移した(wakudoriのG7. 公開側のcommitはpush待ち. pushしたら, wakudoriを使っているPCでは「終了」→`git pull`→`bin\Wakudori.exe`を一度起動).
- **済んだもの**: 確認8(K23)は15件OK. 確認9(K24: `c `ですぐ書く窓とChatGPTの帯, `w `をWSLに, 窓の検索の削除, 設定とトレイの日本語, 種類ごとのTabのメニュー. P5の再確認)は16件OK. 長い質問(K22), Box(K18, K20), 「〜で開く」, WezTermの件も通っている. 固まる件(K29)は会社PCのログでショートカットのアイコンを読む間(0.6〜2秒)と分かり直した.
- **気づいて未対応のもの**: WSLの拡張子のないファイルを開くと`open retry: … (error 5)`(既定のアプリがないためと見た). Hikidashiとwakudoriはexeだけなのでアプリの一覧に出ない(設定のアプリの「アプリを足すフォルダー」に足せば出る, と説明済み).
- **やめたもの・今は不要と言われたもの**: 完全な語の接頭辞(`file `など. K25). 書く窓の整え直しの速さ. バッククォートを打たずにコードを書く工夫.
- **返事待ちの提案**: 外す名前で, WSL側だけ`*`が効く違い(Windows側は名前全体の一致だけ)をそろえるか. 新しいファイルを一覧に足すのを差分にする件(`docs/handoff/確認の記録.md`の経過の7.).
