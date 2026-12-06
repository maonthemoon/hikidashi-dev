# HANDOFF: Hikidashi(Windows向けランチャー)

最終更新: 2026-12-05

新しいセッションでは, まずこのファイルだけを読む(短く保つ). 詳しい記録は`dev/docs/handoff/`にあり, 必要なときに番号や語で`grep`して, その部分だけ読む.

| 知りたいこと | 場所 |
|---|---|
| 仕様(何を押すと何が起きるか) | `SPEC.md`(正本) |
| 決定の番号(A1, K22など)と経緯, 前提, 仮に決めて作ったところ | `dev/docs/handoff/決定事項.md` |
| Windowsでの確認の結果と直した経過 | `dev/docs/handoff/確認の記録.md` |
| セッションごとの記録 | `dev/docs/handoff/会話の記録.md` |
| 強み, 弱み, ほかのランチャーとの比較, 紹介文の書き方 | `dev/POSITIONING.md` |
| 検討のメモ, PoC, READMEとマニュアルの構成, 配る準備 | `dev/docs/01_`〜`04_` |

## 今の状態と次にやること(2026-12-05)
- **気になる(v0.2系. K108. 2026-12-05にv1のe2eで見つけた)**: 先読みでブラウザーの新しいウィンドウを見つけられない間(最長10秒. ログ`chatgpt: no new browser window to hide`), `LockSetForegroundWindow`をかけたままなので, ほかのアプリが前に出られず, その間のホットキーは書く窓を隠す. e2eではEdgeがすでに動いているときに起きた(ケースv28の後のケース8). 実機でブラウザーが開いているときに起きるか, 確認33の結果と合わせて見る.
- **確認33(v0.2.29)の結果待ち(2026-12-04)**: https://claude.ai/artifact/9kNdQDTzjABCpgHxExsw6x (元`dev/docs/check33-src/`). K108(ChatGPTの先読み)を会社PCのChromeとログインしたChatGPTで見る. 結果を受けたら, OKのものの「未確認」の印を決定事項のK108から消し, `確認の記録.md`に書く. K109, K110はe2eで確かめたので確認のページに入れていない.
- **確認35(v0.2.31. K113: MIPIの計算で会社の表のデータの列だけを読む)の結果待ち(2026-12-04)**: https://claude.ai/artifact/U2muLute1ms1s7GHznjb6u (元`dev/docs/check35-src/`). 確認34はM5(会社の表)だけNGで, ほかはOK. 結果を受けたら, K113の「未確認」の印を消し, `確認の記録.md`に書く.
- **Windowsで確かめていないもの(v0.2.7)**: K71, K72, K73. 確認17より前の版で入れたもののうち確認16, 17で通っていないもの(K40〜K57の多く: 計算のモード, クリップボードの履歴, 選択した文字, 拡張, 設定画面の作り直し, ファイルの検索条件など)は, `dev/docs/handoff/確認の記録.md`の「HANDOFFから移した項目」(2026-11-28と2026-11-29の2つ)と決定事項の表で**Windowsでは未確認**の語を探して拾う.
- **消していないブランチ(2026-12-04)**: devの`probe-gpt-bg`(worktree `/home/maon/project/work/hikidashi-probe`)と`k108-e2e`(worktree `/home/maon/project/work/hikidashi-k108-e2e`. devのmainにmerge済み). 消すのはユーザーの了承を得てから(自動の判定で止められた).
- **確認のページの元**: 最新は確認35(元`dev/docs/check35-src/`). 確認33(K108)も結果待ち. 次の確認は`check36-src/`を作る.
- **Raspberry Piで画面を確かめる環境(K57)**: 2026-11-28には, Wineの環境(`~/.wine`)が見つからず使えなかった. 入れ方と, Windowsと違って見えるところは`dev/docs/handoff/確認の記録.md`の「HANDOFFから移した項目(2026-11-29)」.
- **気づいて未対応のもの**: WSLの拡張子のないファイルを開くと`open retry: … (error 5)`(既定のアプリがないためと見た). Hikidashiとwakudoriはexeだけなのでアプリの一覧に出ない(設定のアプリの「アプリを足すフォルダー」に足せば出る, と説明済み).
- **v1(拡張の仕組み)の実装中(2026-12-02)**: 決定はK89, X1〜X29. 設計は`dev/docs/05_v1の拡張の設計.md`(11章に作る順番). 進め方は`AGENTS.md`の「v1の作業」. コードはworktree `/home/maon/project/work/hikidashi-v1`(ブランチ`wip/v1`. `hikidashi-dev`にpush済み). v1のe2eは`v1-e2e`ブランチ(worktree `/home/maon/project/work/hikidashi-v1-e2e`). 11章の0(速さのテスト)と1(行に種類と値)は済んだ(2026-12-02. `wip/v1`の2aeec64. e2eのケース5, 9, 17, 21, 22と全ケース(6を除く), 検索の項目128件が通った). Windowsの実機では見ていない(見た目と動きは変えていないので, 試し版を出すときにまとめて見る). 11章の2(種類ごとの操作)も済んだ(2026-12-04. X18〜X24. `wip/v1`のf6ad6dd, v0.2.30をmergeしたc8cd7f0, v0.2.31(K113)をmergeした53e890e. K113はe2eのケース24が`wip/v1`で通った. e2eは全ケース(6, 23を除く)が通った). `main`の変更は`wip/v1`に入っている(`git log wip/v1..main`が空). 11章の3(一致がないときの行)も済んだ(2026-12-05. X25, X26. `wip/v1`のe03a784. e2eのケース`v28`と全ケース(6を除く)が通った). 引数を取るスクリプトの行が出ているときは差し込みを出さない(X27. `wip/v1`の0c5262a. e2eの`v28`が通った). 11章の4(拡張の一覧と更新, 辞書のデータと辞書モード, snapで計算のほかの行も保存)も済んだ(2026-12-05. X28. `wip/v1`の7fce71e. e2eのケース`v29`〜`v32`と全ケース(6を除く)が通った). **今**: 11章の5(スクリプトの入力に引き出しの検索と候補を出す. X29. モック https://claude.ai/artifact/M6rF4psvGiWMVDNDPJH7v2 )をcodex-loop `v1-arg-choices`(T1〜T3. `hikidashi-v1/.codex-loop/plan.md`)で実装中(2026-12-06). e2eのケース`v33`, `v34`は`v1-e2e`の67347dd. 済んだら`wip/v1`にmergeしてdevにpush, 設計メモの8章と11章を直す. 試し版を出すときに確認のページに入れるもの(X24, X26, X28): 一致がないときの差し込みの行と設定画面の`When nothing matches`, 終わりの通知の吹き出しの見た目, `Create with AI…`からChatGPTに頼む文が貼れて送れるか, 動かすときの入力の日本語入力, `Open WSL here`, 辞書モードの行の見た目と調べる先の一覧, 拡張の一覧の`Updating …`の帯, 会社の辞書のCSVの文字コード. 作るときに確かめること: Copilot CLIを対話なしで動かせるか, ConfluenceのAPIの回数の制限, AsanaのトークンとTeamsのワークフローが会社で使えるか(11章の終わり).
- **UIレビュー1の直し(K103. 2026-12-02)**: v0.2.27で出し, 確認31は全部OK.
