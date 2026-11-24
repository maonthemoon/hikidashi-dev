# HANDOFF: Hikidashi(Windows向けランチャー)

最終更新: 2026-11-25

新しいセッションでは, まずこのファイルだけを読む(短く保つ). 詳しい記録は`dev/docs/handoff/`にあり, 必要なときに番号や語で`grep`して, その部分だけ読む.

| 知りたいこと | 場所 |
|---|---|
| 仕様(何を押すと何が起きるか) | `SPEC.md`(正本) |
| 決定の番号(A1, K22など)と経緯, 前提, 仮に決めて作ったところ | `dev/docs/handoff/決定事項.md` |
| Windowsでの確認の結果と直した経過 | `dev/docs/handoff/確認の記録.md` |
| セッションごとの記録 | `dev/docs/handoff/会話の記録.md` |
| 検討のメモ, PoC, READMEとマニュアルの構成, 配る準備 | `dev/docs/01_`〜`04_` |

## 書き方の決まり
- このファイルには「今の状態」と「次にやること」だけを書き, 6KBほどに収める. 済んだことは`dev/docs/handoff/確認の記録.md`の終わりに移す.
- 決定は`dev/docs/handoff/決定事項.md`の3章の表に1行足し, 仕様が変わったら`SPEC.md`, `README.md`, マニュアル(`docs/manual-src/index.html`)も直す.
- セッションの終わりに`dev/docs/handoff/会話の記録.md`に1行足す.

## 作り方(Raspberry Pi)
- テスト, マニュアル, exe: ルートで`./tools/build-exe.sh`(`cargo test`→`docs/index.html`→`x86_64-pc-windows-gnu`でビルド→`dev/bin/Hikidashi.exe`). ソースはルートで, 確認用のexeと文書は`dev/`でcommitしてpushする(K10, K34).
- 確認のページ: 元`dev/docs/checkN-src/index.html`を`uv run ~/.claude/skills/anthropic-html/scripts/build_html.py`で1ファイルにし, CSSのコメントの他社名を消して(`tools/build-manual.sh`と同じ処理), `Artifact`で出す(出し直すときは同じファイル. 新しいセッションでは先に`read`). 試す文はコピーボタンで渡し, PCの切り替えは付けない.
- クレートは`windows`, `serde`, `toml`, `serde_json`, `rusqlite`(bundled), `rquickjs`(K41)だけ. `windows`の機能を足すのはよい.

## 今の状態と次にやること(2026-11-24夜の終わり)
- **dupinに寄せる(K40〜K42)のコードをmainにまとめた(2026-11-25)**: 計算はcalcモード(`= `), 絞り込み, 選んだ文字で開く(`Ctrl+Alt+Space`), `Copy file`, 最近のもの, クリップボードの履歴(`cb `), スクリプト, `--query`, JavaScriptの拡張と`rffe `. 確認用のexeも作り直した. **どれもWindowsでは未確認**. RFFEのパリティ(SAを含む12ビット)は規格書で未確認. 残り: SPEC, README, マニュアル, 比較表, 設定を書かせるプロンプト, 紹介のデモの「計算」の場面(空), 確認のページ, 型番の拡張をユーザーに渡す(リポジトリに入れない. scratchpadの`pn/extensions/pn.js`), `.claude/worktrees/`の片付け. 設定画面の接頭辞は10個になり, 見た目は未確認.
- **自宅で試した結果を直した(K43, 2026-11-25)**: 設定画面のスクロール, 「最近のもの」は初めはオフ, 計算のモードの中の`rffe `, 設定画面とトレイのダーク(`dark.rs`), 入力欄の案内の左の欠け(原因は推定. 再現できていない). **Windowsでは未確認**. 計算はユーザーが確認してOK.
- **設定画面の作り直し(Q13, 2026-11-25): 返事待ち**. 触れる試作 https://claude.ai/artifact/1XBVi6Jxg6DZ9k8Q3AS51V (元`dev/docs/ask13-src/`). 左の選択の強調, カードか罫線, スイッチか, 「接頭辞」の呼び名(おすすめは「キーワード」), 区分の分け方, ほかの言葉. **答えが来るまで実装しない**.
- **自宅のWindowsでも確認する(2026-11-25. ユーザー)**: ActionsのArtifactsのZIPで確かめる.
- **辞書はexeと別のファイルで同梱する形に変えた(K35, K36)**: 公開リポジトリの`bin/`とZIPに`SKK-JISYO.L`とGPLの本文(`tools/update-dict.sh`). exeと一緒に`%LOCALAPPDATA%\Hikidashi`に写す. 確認用の`dev/bin/`にも辞書(UTF-8版)を置いた. ネットから取るのは, exeの隣に辞書がないときだけ.
- **リポジトリを分けた(K34)**: 公開用の`hikidashi`(新しい履歴. **まだ非公開**)と, 開発用の`hikidashi-dev`(この`dev/`. 古い履歴ごと). 配る準備の1.〜6.は済み(K33, K34). **Windowsでは未確認**: 辞書を写して読む形(K35. `:stats`のDictionaryが約147,000, `kaigi`で会議), ダークモード(K39), マニュアルの場所を変えたこと(トレイの`Manual`), ActionsのZIP. 公開の前に会社PCで確かめる(K39のQ4).
- **会社PCでやること(ユーザーに伝えた)**: 今のcloneで`git remote set-url origin https://github.com/maonthemoon/hikidashi-dev.git`→`git pull`. 以後も`bin\Hikidashi.exe`で確かめる.
- **紹介はdupinと同じ形にした(K38)**: GitHub Pagesのトップに動くデモのページ(元`dev/docs/site-src/index.html`, `./tools/build-manual.sh`で作る), マニュアルは`docs/manual.html`. READMEは静止画とリンク. ユーザーに見てもらっている(Pagesは公開してから有効にする).
- **ダークモードを作った(K39)**: ランチャーの窓と書く窓だけ. 初めは自動(Windowsのアプリのモード). Windowsでは未確認.
- **次は確認11(会社PC)**: 指示は`dev/docs/handoff/確認11の指示.md`(項目, 準備のコマンド, 作り方, 結果が来たら). ユーザーは別のセッションで作らせる予定.
- **次は7.(公開. ユーザーの了承を得てから)**: 公開用のリポジトリで会社の情報がないかを最後に確かめ, 公開にし, GitHub Pagesでマニュアル(`docs/index.html`)を出し, `v0.1.0`のタグでリリース. その前に会社PCでK35を確かめるかはユーザーに聞く.
- **配る準備(K31)**: wakudoriと同じ形に整理する(`dev/docs/04_配る準備.md`の4章). 1.〜3.は済み. wakudoriもexeを`bin\Wakudori.exe`に移した(wakudoriのG7. 公開側のcommitはpush待ち. pushしたら, wakudoriを使っているPCでは「終了」→`git pull`→`bin\Wakudori.exe`を一度起動).
- **済んだもの**: 確認8(K23)は15件OK. 確認9(K24: `c `ですぐ書く窓とChatGPTの帯, `w `をWSLに, 窓の検索の削除, 設定とトレイの日本語, 種類ごとのTabのメニュー. P5の再確認)は16件OK. 長い質問(K22), Box(K18, K20), 「〜で開く」, WezTermの件も通っている. 固まる件(K29)は会社PCのログでショートカットのアイコンを読む間(0.6〜2秒)と分かり直した.
- **気づいて未対応のもの**: WSLの拡張子のないファイルを開くと`open retry: … (error 5)`(既定のアプリがないためと見た). Hikidashiとwakudoriはexeだけなのでアプリの一覧に出ない(設定のアプリの「アプリを足すフォルダー」に足せば出る, と説明済み).
- **やめたもの・今は不要と言われたもの**: 完全な語の接頭辞(`file `など. K25). 書く窓の整え直しの速さ. バッククォートを打たずにコードを書く工夫.
- **返事待ちの提案**: 外す名前で, WSL側だけ`*`が効く違い(Windows側は名前全体の一致だけ)をそろえるか. 新しいファイルを一覧に足すのを差分にする件(`dev/docs/handoff/確認の記録.md`の経過の7.).
