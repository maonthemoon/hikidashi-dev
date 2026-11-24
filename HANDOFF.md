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
- **確認10まで全部通った**(2026-11-24夜, 会社PCで15件全部OK. ページの表記は「私用PC」のまま). 作ったものの確認は一区切り. 次は配る準備(K31, `docs/04_配る準備.md`の4章)の2.(辞書を取ってくる形, `--remap-path-prefix`, LICENSEと`THIRD-PARTY-NOTICES.txt`, exeのバージョン情報)から. 私用PCで試すときは, GitHubのページから`bin/Hikidashi.exe`を落として起動する(プロパティで「許可する」).
- **配る準備(K31)**: wakudoriと同じ形に整理する方針と順番を決めた(`docs/04_配る準備.md`の4章). 確認10が通ってから, 辞書を取ってくる形, exeの中のパスの除去, ライセンス表記を作る. 分割(今のリポジトリを`hikidashi-dev`に改名, 公開用は新しい履歴), Actions, README, 公開は一気に行う. wakudoriもexeを`bin\Wakudori.exe`に移した(wakudoriのG7. 公開側のcommitはpush待ち. pushしたら, wakudoriを使っているPCでは「終了」→`git pull`→`bin\Wakudori.exe`を一度起動).
- **待っているもの**: 最初の確認(J9) https://claude.ai/artifact/SJnVAT4q5KRQydtNPUhN2A をそのとき試したブラウザーで開いて「結果をコピー」(どの項目が未確認かを出すため).
- **済んだもの**: 確認8(K23)は15件OK. 確認9(K24: `c `ですぐ書く窓とChatGPTの帯, `w `をWSLに, 窓の検索の削除, 設定とトレイの日本語, 種類ごとのTabのメニュー. P5の再確認)は16件OK. 長い質問(K22), Box(K18, K20), 「〜で開く」, WezTermの件も通っている. 固まる件(K29)は会社PCのログでショートカットのアイコンを読む間(0.6〜2秒)と分かり直した.
- **気づいて未対応のもの**: WSLの拡張子のないファイルを開くと`open retry: … (error 5)`(既定のアプリがないためと見た). Hikidashiとwakudoriはexeだけなのでアプリの一覧に出ない(設定のアプリの「アプリを足すフォルダー」に足せば出る, と説明済み).
- **やめたもの・今は不要と言われたもの**: 完全な語の接頭辞(`file `など. K25). 書く窓の整え直しの速さ. バッククォートを打たずにコードを書く工夫.
- **返事待ちの提案**: 外す名前の初期値の`target`と`obj`(同じ名前の自分のフォルダーも外れる)と, WSL側だけ`*`が効く違いを直すか.  新しいファイルを一覧に足すのを差分にする件(`docs/handoff/確認の記録.md`の経過の7.).
