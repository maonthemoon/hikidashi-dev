# HANDOFF: Hikidashi(Windows向けランチャー)

最終更新: 2026-11-28

新しいセッションでは, まずこのファイルだけを読む(短く保つ). 詳しい記録は`dev/docs/handoff/`にあり, 必要なときに番号や語で`grep`して, その部分だけ読む.

| 知りたいこと | 場所 |
|---|---|
| 仕様(何を押すと何が起きるか) | `SPEC.md`(正本) |
| 決定の番号(A1, K22など)と経緯, 前提, 仮に決めて作ったところ | `dev/docs/handoff/決定事項.md` |
| Windowsでの確認の結果と直した経過 | `dev/docs/handoff/確認の記録.md` |
| セッションごとの記録 | `dev/docs/handoff/会話の記録.md` |
| 強み, 弱み, ほかのランチャーとの比較, 紹介文の書き方 | `dev/POSITIONING.md` |
| 検討のメモ, PoC, READMEとマニュアルの構成, 配る準備 | `dev/docs/01_`〜`04_` |

## 書き方の決まり
- このファイルには「今の状態」と「次にやること」だけを書き, 6KBほどに収める. 済んだことは`dev/docs/handoff/確認の記録.md`の終わりに移す.
- 決定は`dev/docs/handoff/決定事項.md`の3章の表に1行足し, 仕様が変わったら`SPEC.md`, `README.md`, マニュアル(`docs/manual-src/index.html`)も直す.
- セッションの終わりに`dev/docs/handoff/会話の記録.md`に1行足す.

## 作り方(Raspberry Pi)
- テスト, マニュアル, exe: ルートで`./tools/build-exe.sh`(`cargo test`→`docs/index.html`→`x86_64-pc-windows-gnu`でビルド→`out/Hikidashi.exe`. commitしない). ソースはルートで, 文書は`dev/`でcommitしてpushする(K10, K34).
- 確認のページ: 元`dev/docs/checkN-src/index.html`を`uv run ~/.claude/skills/anthropic-html/scripts/build_html.py`で1ファイルにし, CSSのコメントの他社名を消して(`tools/build-manual.sh`と同じ処理), `Artifact`で出す(出し直すときは同じファイル. 新しいセッションでは先に`read`). 試す文はコピーボタンで渡し, PCの切り替えは付けない.
- クレートは`windows`, `serde`, `toml`, `serde_json`, `rusqlite`(bundled), `rquickjs`(K41)だけ. `windows`の機能を足すのはよい.

## 今の状態と次にやること(2026-11-27)
- **確認16の結果(2026-11-27)**: OK 26 / NG 2 / 気になる 2. Q6(再起動)を直し(K67), O5の`Share…`を消し, I4は画像のあとChatGPTを前に戻してEnterを押すようにした(K68). v0.2.5でリリース. Windowsでは未確認(Q6, I4を試してもらう).
- **`?`の一覧にHikidashiの機能を入れた(K69), 空白でつないだ条件を「かつ」にした(K70). v0.2.6(2026-11-27)**: codex-loopで作り(ブランチ`codex-loop/help-list`. mainにmerge済み), `SPEC.md`の6.12, 6.14, README, マニュアルも直した. **Windowsでは未確認**(`?`の一覧, `? rf`などの絞り込み, キー操作の行の`Enter`でマニュアルのその場所が開くか, `kind:pdf 見積`). **次は確認17(会社PC. v0.2.6)**: https://claude.ai/artifact/HXyKfgvLZ7TyCtkNoguv7H (元`dev/docs/check17-src/`. 22項目. 確認16のQ6, I4, O5, K65, K66も入れた).
- **RFの計算の端の値をscikit-rfに合わせた(K64, 2026-11-27)**: ∞, 開放と短絡, |Γ|>1の負のVSWRとリターンロス. `cargo test`とscikit-rfとの突き合わせ(`dev/tools/check-rf/run.sh`. 419項目)で確かめた. v0.2.2でリリースした. v0.2.3でトレイのツールチップに版を出した(K65. Windowsでは未確認). Windowsの操作の`Toggle dark mode`を消した(K66. v0.2.4. 確認16のQ5は飛ばしてもらう).
- **v0.2.0をリリースした(K62, 2026-11-27)**: dupinとの差から選んでもらったもの(`?`の一覧, `kind:`, パスの`Backspace`で親, Windowsの操作3つ, `Ctrl+S`と`snap `, `Open with…`, `Share…`, `Attach to new mail`, `cal `のOutlookの予定)と, 書く窓での画像の添付. 4つはサブエージェントで作りmainにまとめた. Raspberry PiのWineで動くところまで確かめた. **次は確認16(会社PC)**: https://claude.ai/artifact/N4FtE8UXa34mSmUzbfDV8h (元`dev/docs/check16-src/`). Windowsでしか分からないもの: Open withの一覧, 共有のウィンドウが残るか, Outlookの予定(和暦の設定), ChatGPTへの画像の貼り付け. v0.2.1で, 書く窓のまま前面がエクスプローラーに移ったときは隠さず, 画像を落とせるようにした(K63. Windowsでは未確認).
- **Raspberry Piで画面を確かめられる(K57, 2026-11-26)**: Hangover(Wine) 11.16, Xvfb, xdotool, xclip(Codexが入れた). Wineの環境に日本語フォント(Noto Sans CJK JP)を入れ, 置き換え(`Yu Gothic UI`など)をregeditで登録すれば日本語も出る. ウィンドウマネージャーがないので, フォーカスと表示がずれることがある(N3が不安定, 途中で入力が効かなくなった). 日本語入力, アイコンの字, 書く窓の見た目はWindowsと違う. 確認14は34件中24件OK. 残り(N3, M2, D1の点滅, D2, D4, F2)はWindowsで見る.
- **ファイルの検索条件(K56, 2026-11-26)**: ANDは`&`必須. `|`, `!`, 括弧, 二重引用符にも対応. Raspberry Piの画面で確かめた. 名前と条件を`|`でまぜたときの並びをK57で直した. **Windowsでは未確認**.
- **dupinに寄せる(K40〜K42)のコードをmainにまとめた(2026-11-25)**: 計算はcalcモード(`= `), 絞り込み, 選んだ文字で開く(`Ctrl+Alt+Space`), `Copy file`, 最近のもの, クリップボードの履歴(`cb `), スクリプト, `--query`, JavaScriptの拡張と`rffe `. 確認用のexeも作り直した. **どれもWindowsでは未確認**. RFFEのパリティ(SAを含む12ビット)は規格書で未確認. 残り: SPEC, README, マニュアル, 比較表, 確認のページ, 型番の拡張(2026-11-26にユーザーへ渡した. リポジトリに入れない. 本体はPiの`~/project/scratch/hikidashi-private/extensions/pn.js`. 今の`crates/ext`で読み解けることを確認, Windowsでは未確認. 値から型番を探す機能はない), `.claude/worktrees/`の片付け.
- **自宅で試した結果を直した(K43, 2026-11-25)**: 設定画面のスクロール, 「最近のもの」は初めはオフ, 計算のモードの中の`rffe `, 設定画面とトレイのダーク(`dark.rs`), 入力欄の案内の左の欠け(原因は推定. 再現できていない). **Windowsでは未確認**. 計算はユーザーが確認してOK.
- **設定画面を作り直した(K44, 2026-11-25)**: すぐ反映(K45), 設定プロンプトのコピー(`core/src/prompt.rs`), 部品を自分で描く形(`parts.rs`, GDI+), カード, 8区分, エイリアスに統合, 除外する名前を1つに. 仕様, README, マニュアルも直した. 完成形の絵 https://claude.ai/artifact/BmCtA9CCMgs8FVybjRhDgq (元`dev/docs/view1-src/`). **Windowsでは未確認**(写真をもらって直す).
- **置いた場所のexeがそのまま動く(K47), マニュアルは`docs\manual.html`を開く(K46)**. 更新は`Quit`→`git pull`→起動. `build-exe.sh`が`dev/docs/manual.html`にも写す. **Windowsでは未確認**(前の版が動いたまま新しい版を起動→入れ替わり, 写しが消えるか, トレイの`Manual`, 自動起動の登録先).
- **動くデモをマニュアルとREADMEにも入れた(K48)**. 元は`dev/docs/demo-src/`. 変えたら`./tools/build-manual.sh`と`uv run tools/make-demo.py`.
- **自宅での確認の直し(K49)**: テーマの切り替え, アイコン, 書く窓の点, rffe. **書く窓のダークがおかしい件は写真待ち**.
- **確認12(自宅)の結果を直した(K50, 2026-11-26)**: 43件中OK 31. 貼り付けで落ちる件(**推定. 再現していない**. 落ちたら`hikidashi.log`に`crash:`の行), 書く窓のダークとスクロールと点, 印の引き継ぎ, `*.pdf`, ZIPの中身, `rffe`→`mipi`. **Windowsでは未確認**. E1〜E8はまだ試せていない. N4(選択した文字で開く)は原因未特定で, `selection hotkey:`の行のログを頼んだ. 入れていないもの: スクリプト, 自作の拡張, `--query`, WSL, Box.
- **確認13の結果を直した(K51, 2026-11-26)**: 落ちた原因はログで分かった(空の文字を`DrawTextW`に渡していた. K50の推定は誤り). 選択した文字, 印, 書く窓, ローマ字の`*`など. **Windowsでは未確認**.
- **公開した(K58, K59, 2026-11-26)**: `hikidashi`を公開し, `v0.1.0`をリリースした(ZIP, `bin/Hikidashi.exe`の差し替えcommit, Pages https://maonthemoon.github.io/hikidashi/ , 説明文はREADMEの1行, シークレットの検査とpush保護はオン). 確認15は会社PCでOK 17/18, NGのN1(窓が出たまま選んだ文字)を直し, 会社PCで直ったことを確かめた. 試しのリリースとタグ`v0.1.0-rc.1`は消した. **次の版も, ソースを直して`version`を上げ, `v`のタグを打つ(`-`付きは試しの版)**.
- **MIPIを作り直し, Tabと→を入れ替えた(K52, 2026-11-26)**: 帯, 厳密な長さ, `sa=`などの名前, 補完. Masked Writeの値は持たず, `[ext.mipi] masked_write`に書く(社外秘の資料の値はリポジトリに入れない). **Windowsでは未確認**(確認14で見る).
- **動く画像**: 必ず`tools/make-demo.py`を使う(一時フォルダーの写しを使わない). ロック待ちがあるので, バックグラウンドで動かす(4枚で約6分). 確認14のZIP(`e877e00`)のマニュアルのデモは「計算」で止まる(exeには関係ない).
- **強みを整理し, 紹介のページ, マニュアル, READMEを書き直した(K53, 2026-11-26)**: ユーザーが了承(2026-11-26). 公開のときに, GitHubの説明文をREADMEの1行に合わせる. 出す前に`:stats`(検索, 表示, メモリ)を測り直し, 紹介のページの「待たせない」の数字を直す. 会社PCはWindows 11(2026-11-26にユーザーが回答). `:stats`はユーザーの返事待ち. 見出しと比べ方は決まり, 直した(K54). デモのChatGPTの2場面はPAの短い質問→長い質問でつなげるが, P1dBは却下. ユーザーが選んだ「DohertyとETの違いは」→「PAの方式の選び方」にした(答えの例文は調べて書いたもの. ChatGPTの実際の答えではない).
- **自宅のWindowsでも確認する(2026-11-25. ユーザー)**: ActionsのArtifactsのZIPで確かめる.
- **リポジトリを分けた(K34)**: 公開用の`hikidashi`(新しい履歴. 2026-11-26に公開)と, 開発用の`hikidashi-dev`(この`dev/`. 古い履歴ごと). 配る準備の1.〜6.は済み(K33, K34). **Windowsでは未確認**: 辞書を写して読む形(K35. `:stats`のDictionaryが約147,000, `kaigi`で会議), ダークモード(K39), マニュアルの場所を変えたこと(トレイの`Manual`), ActionsのZIP. 公開の前に会社PCで確かめる(K39のQ4).
- **会社PCは公開の`hikidashi`だけをpullする(K61, 2026-11-26. ユーザー)**: Windowsで確かめる直しは, 版を上げて`v`のタグでリリースする. 会社PCでは`hikidashi`を新しくcloneし, `hikidashi-dev`のフォルダーは使わない(ユーザーに伝えた).
- **紹介はdupinと同じ形にした(K38)**: GitHub Pagesのトップに動くデモのページ(元`dev/docs/site-src/index.html`, `./tools/build-manual.sh`で作る), マニュアルは`docs/manual.html`. READMEは静止画とリンク. ユーザーに見てもらっている(Pagesは公開してから有効にする).
- **次は確認11(会社PC)**: 指示は`dev/docs/handoff/確認11の指示.md`(項目, 準備のコマンド, 作り方, 結果が来たら). ユーザーは別のセッションで作らせる予定.
- **次は7.(公開. ユーザーの了承を得てから)**: 公開用のリポジトリで会社の情報がないかを最後に確かめ, 公開にし, GitHub Pagesでマニュアル(`docs/index.html`)を出し, `v0.1.0`のタグでリリース. その前に会社PCでK35を確かめるかはユーザーに聞く.
- **配る準備(K31)**: wakudoriと同じ形に整理する(`dev/docs/04_配る準備.md`の4章). 1.〜3.は済み. wakudoriもexeを`bin\Wakudori.exe`に移した(wakudoriのG7. 公開側のcommitはpush待ち. pushしたら, wakudoriを使っているPCでは「終了」→`git pull`→`bin\Wakudori.exe`を一度起動).
- **済んだもの**: 確認8(K23)は15件OK. 確認9(K24: `c `ですぐ書く窓とChatGPTの帯, `w `をWSLに, 窓の検索の削除, 設定とトレイの日本語, 種類ごとのTabのメニュー. P5の再確認)は16件OK. 長い質問(K22), Box(K18, K20), 「〜で開く」, WezTermの件も通っている. 固まる件(K29)は会社PCのログでショートカットのアイコンを読む間(0.6〜2秒)と分かり直した.
- **気づいて未対応のもの**: WSLの拡張子のないファイルを開くと`open retry: … (error 5)`(既定のアプリがないためと見た). Hikidashiとwakudoriはexeだけなのでアプリの一覧に出ない(設定のアプリの「アプリを足すフォルダー」に足せば出る, と説明済み).
- **やめたもの・今は不要と言われたもの**: 完全な語の接頭辞(`file `など. K25). 書く窓の整え直しの速さ. バッククォートを打たずにコードを書く工夫.
- **返事待ちの提案**: 新しいファイルを一覧に足すのを差分にする件(`dev/docs/handoff/確認の記録.md`の経過の7.).
