# HANDOFF: Hikidashi(Windows向けランチャー)

最終更新: 2026-11-29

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

## 今の状態と次にやること(2026-11-28)
- **killの一覧をソフトごとに1行にする(K86. 作った. リリース前. 2026-11-29)**: codex-loop(計画`kill-by-app`)で2作業を作り, 作業ブランチ`wip/kill-by-app`(`hikidashi-dev`にだけ送った. mainにはまだmergeしていない)でe2eが全部通った(ケース9: `k `だけの`Enter`では何も終わらない(K87), メモ帳2つが1行で`Enter`で両方終わる, タイトルで探すと太字, フォルダー2つが`close`で閉じタスクバーが残る). SPEC 6.6, README, マニュアル, e2e.ymlの辞書の場所(K82)も直した. **次は**mainに入れて版を上げ, 確認のページ(`check22-src/`)で実機を見る: 日本語のWindowsで1行目が`メモ帳`などになるか, Teams/Excelの裏のプロセスが同じ行に入るか, エクスプローラーの応答なしの`kill`/`restart`(e2eでは作れない). 片付け: `git push dev --delete wip/kill-by-app`.
- **マウスでモードを選ぶ(K84. 仕様は決まった. 実装は待つとユーザー. 2026-11-29)**: モック https://claude.ai/artifact/8epn8urNnfVX6sUmvur2Y5 (元`dev/mock-src/mode-picker.html`). 始めるときは, 先にSPEC, README, マニュアルの該当箇所と, 登録の設定(`Keywords`)の形を決める. 2つ以上の作業になるのでcodex-loopを使うか聞く.
- **確認21(v0.2.16)はOK 11 / 気になる 1(2026-11-28)**: https://claude.ai/artifact/KUEryRM9bEdBMJyNsuKQha . S2(文と画像)が送られるまで約10秒. **次は`chatgpt:`のログ(頼んだ)で内訳を見て縮める**(開いて前に出るまで, 前に出てからの2.5秒, 文を貼ったあとの0.8秒, 画像を貼ってから送信ボタンが押せるまで). 済んだら`git push dev --delete wip/compose-stay`と`.codex-loop/worktrees/compose-stay`の片付け.
- **K77を作った(2026-11-28. リリース前)**: ChatGPTの書く窓(決め打ちの待ちをやめる, `Esc`まで閉じない, 出し直したら全部選んだ形, 検索に画像を貼ったら書く窓). codex-loop(計画`compose-stay`)で3作業を作り, 作業ブランチ`wip/compose-stay`(`hikidashi-dev`にだけ送った. mainにはまだmergeしていない)でe2eが全部通った(ケース8を足した. 画像を貼り終わるまで約4.8秒). README, マニュアル, SPEC, 設定画面の説明も直した. mainに入れてv0.2.12でリリースした. 確認20(v0.2.12)はOK 17 / NG 1(P2: 入力欄が空で送られない). K78で直してv0.2.13, 送信ボタンの名前(K79)を足してv0.2.14. 確認20は個人のPC(ログインしていないEdge)で見た.
- **確認17の結果(2026-11-28)**: OK 20 / NG 1 / 気になる 1. V2(再起動), I2(画像のあとの文が先に送られる)を直し(K73), 要望のエイリアスのファイルとフォルダー(K71), 設定画面と設定ファイルのフォルダーを実際のパスで書く(K72)を作った. v0.2.7でリリース. 確認18(v0.2.9)はOK 23 / NG 1(I2) / 気になる 2(A6, H2). K76で直してv0.2.10. 確認19(v0.2.11)はOK 9/9.
- **Windowsで確かめていないもの(v0.2.7)**: K71, K72, K73. 確認17より前の版で入れたもののうち確認16, 17で通っていないもの(K40〜K57の多く: 計算のモード, クリップボードの履歴, 選択した文字, 拡張, 設定画面の作り直し, ファイルの検索条件など)は, `dev/docs/handoff/確認の記録.md`の「HANDOFFから移した項目(2026-11-28)」と決定事項の表で**Windowsでは未確認**の語を探して拾う.
- **確認のページの元**: 最新は確認21(元`dev/docs/check21-src/`). 次の確認は`check22-src/`を作る.
- **e2eを入れ, 起動し直しの本当の原因を直した(K75, v0.2.9, 2026-11-28)**: ActionsのWindowsで再現し, 直したブランチで全部通った(起動し直し, `?`のアイコンとタグ, 印, 実際のパス, エイリアスを足すウィンドウと行は画像でも確認). 進め方(モック → codex-loop → `wip/`を`hikidashi-dev`でe2e → 実機)は`AGENTS.md`の末尾.
- **`?`のアイコンとタグ, 出し直しても印を残す(K74, 2026-11-28)**: Q19の回答(全部おすすめ)で作り, v0.2.8でリリース. 確認18をv0.2.8の28項目にした. **Windowsでは未確認**.
- **返事待ち**: `:stats`を測り直して紹介のページの「待たせない」の数字を直す件, 書く窓のダークがおかしい件の写真.
- **Raspberry Piで画面を確かめられる(K57, 2026-11-26. 2026-11-28にはWineの環境(`~/.wine`)が見つからず使えなかった)**: Hangover(Wine) 11.16, Xvfb, xdotool, xclip(Codexが入れた). Wineの環境に日本語フォント(Noto Sans CJK JP)を入れ, 置き換え(`Yu Gothic UI`など)をregeditで登録すれば日本語も出る. ウィンドウマネージャーがないので, フォーカスと表示がずれることがある(N3が不安定, 途中で入力が効かなくなった). 日本語入力, アイコンの字, 書く窓の見た目はWindowsと違う. 確認14は34件中24件OK. 残り(N3, M2, D1の点滅, D2, D4, F2)はWindowsで見る.
- **気づいて未対応のもの**: WSLの拡張子のないファイルを開くと`open retry: … (error 5)`(既定のアプリがないためと見た). Hikidashiとwakudoriはexeだけなのでアプリの一覧に出ない(設定のアプリの「アプリを足すフォルダー」に足せば出る, と説明済み).
- **やめたもの・今は不要と言われたもの**: 完全な語の接頭辞(`file `など. K25). 書く窓の整え直しの速さ. バッククォートを打たずにコードを書く工夫.
- **返事待ちの提案**: 新しいファイルを一覧に足すのを差分にする件(`dev/docs/handoff/確認の記録.md`の経過の7.).
