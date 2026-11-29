# HANDOFF: Hikidashi(Windows向けランチャー)

最終更新: 2026-11-30

新しいセッションでは, まずこのファイルだけを読む(短く保つ). 詳しい記録は`dev/docs/handoff/`にあり, 必要なときに番号や語で`grep`して, その部分だけ読む.

| 知りたいこと | 場所 |
|---|---|
| 仕様(何を押すと何が起きるか) | `SPEC.md`(正本) |
| 決定の番号(A1, K22など)と経緯, 前提, 仮に決めて作ったところ | `dev/docs/handoff/決定事項.md` |
| Windowsでの確認の結果と直した経過 | `dev/docs/handoff/確認の記録.md` |
| セッションごとの記録 | `dev/docs/handoff/会話の記録.md` |
| 強み, 弱み, ほかのランチャーとの比較, 紹介文の書き方 | `dev/POSITIONING.md` |
| 検討のメモ, PoC, READMEとマニュアルの構成, 配る準備 | `dev/docs/01_`〜`04_` |

## 今の状態と次にやること(2026-11-29)
- **killの一覧をソフトごとに1行にする(K86. 作った. リリース前. 2026-11-29)**: codex-loop(計画`kill-by-app`)で2作業を作り, 作業ブランチ`wip/kill-by-app`(`hikidashi-dev`にだけ送った. mainにはまだmergeしていない)でe2eが全部通った(ケース9: `k `だけの`Enter`では何も終わらない(K87), メモ帳2つが1行で`Enter`で両方終わる, タイトルで探すと太字, フォルダー2つが`close`で閉じタスクバーが残る). SPEC 6.6, README, マニュアル, e2e.ymlの辞書の場所(K82)も直した. **次は**mainに入れて版を上げ, 確認のページ(`check22-src/`)で実機を見る: 日本語のWindowsで1行目が`メモ帳`などになるか, Teams/Excelの裏のプロセスが同じ行に入るか, エクスプローラーの応答なしの`kill`/`restart`(e2eでは作れない). 片付け: `git push dev --delete wip/kill-by-app`.
- **マウスでモードを選ぶ(K84, K88. 作った. リリース前. 2026-11-30)**: codex-loop(計画`mode-ring`)の3作業がe2eまで通った. ブランチ`codex-loop/mode-ring`(作業場所`.claude/worktrees/mode-ring/.codex-loop/worktrees/mode-ring`. `main`の上に4commit. 公開側へはまだ送っていない. e2eの仮のcommitは`hikidashi-dev`の`wip/codex-loop/mode-ring`). マニュアルと紹介のページは作り直して入れた(devの`main`のK86の説明も入るので, **K86を先にmainへ入れる**). e2eはdevのブランチ`mode-ring-e2e`のケース10〜12(ここではK86のケース9を`if ($false)`で外してある. devの`main`に入れるときは外した所を戻す). **残り**: READMEの動く画像(`tools/make-demo.py`)はRaspberry Piに`libatk-1.0`がなく作れなかった(`sudo apt-get install libatk1.0-0`などを入れてから作る). 実機で見ること: 円弧の見た目と動き, 幅1366pxで150%などでウィンドウの中に並ぶ形(結果の行の文字と重なる. ボタンがランチャーの下にはみ出すことがある), 設定画面の枠のメニューの見た目(自前で描いた. 選んだ行が青), ダーク.
- **確認21(v0.2.16)はOK 11 / 気になる 1(2026-11-28)**: https://claude.ai/artifact/KUEryRM9bEdBMJyNsuKQha . S2(文と画像)が送られるまで約10秒. **次は`chatgpt:`のログ(頼んだ)で内訳を見て縮める**(開いて前に出るまで, 前に出てからの2.5秒, 文を貼ったあとの0.8秒, 画像を貼ってから送信ボタンが押せるまで). 済んだら`git push dev --delete wip/compose-stay`と`.codex-loop/worktrees/compose-stay`の片付け.
- **Windowsで確かめていないもの(v0.2.7)**: K71, K72, K73. 確認17より前の版で入れたもののうち確認16, 17で通っていないもの(K40〜K57の多く: 計算のモード, クリップボードの履歴, 選択した文字, 拡張, 設定画面の作り直し, ファイルの検索条件など)は, `dev/docs/handoff/確認の記録.md`の「HANDOFFから移した項目」(2026-11-28と2026-11-29の2つ)と決定事項の表で**Windowsでは未確認**の語を探して拾う.
- **確認のページの元**: 最新は確認21(元`dev/docs/check21-src/`). 次の確認は`check22-src/`を作る.
- **返事待ち**: `:stats`を測り直して紹介のページの「待たせない」の数字を直す件, 書く窓のダークがおかしい件の写真.
- **Raspberry Piで画面を確かめる環境(K57)**: 2026-11-28には, Wineの環境(`~/.wine`)が見つからず使えなかった. 入れ方と, Windowsと違って見えるところは`dev/docs/handoff/確認の記録.md`の「HANDOFFから移した項目(2026-11-29)」.
- **気づいて未対応のもの**: WSLの拡張子のないファイルを開くと`open retry: … (error 5)`(既定のアプリがないためと見た). Hikidashiとwakudoriはexeだけなのでアプリの一覧に出ない(設定のアプリの「アプリを足すフォルダー」に足せば出る, と説明済み).
- **返事待ちの提案**: 新しいファイルを一覧に足すのを差分にする件(`dev/docs/handoff/確認の記録.md`の経過の7.).
