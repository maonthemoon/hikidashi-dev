# HANDOFF: Hikidashi(Windows向けランチャー)

最終更新: 2026-12-04

新しいセッションでは, まずこのファイルだけを読む(短く保つ). 詳しい記録は`dev/docs/handoff/`にあり, 必要なときに番号や語で`grep`して, その部分だけ読む.

| 知りたいこと | 場所 |
|---|---|
| 仕様(何を押すと何が起きるか) | `SPEC.md`(正本) |
| 決定の番号(A1, K22など)と経緯, 前提, 仮に決めて作ったところ | `dev/docs/handoff/決定事項.md` |
| Windowsでの確認の結果と直した経過 | `dev/docs/handoff/確認の記録.md` |
| セッションごとの記録 | `dev/docs/handoff/会話の記録.md` |
| 強み, 弱み, ほかのランチャーとの比較, 紹介文の書き方 | `dev/POSITIONING.md` |
| 検討のメモ, PoC, READMEとマニュアルの構成, 配る準備 | `dev/docs/01_`〜`04_` |

## 今の状態と次にやること(2026-12-04)
- **確認33(v0.2.29)の結果待ち(2026-12-04)**: https://claude.ai/artifact/9kNdQDTzjABCpgHxExsw6x (元`dev/docs/check33-src/`). K108(ChatGPTの先読み)を会社PCのChromeとログインしたChatGPTで見る. 結果を受けたら, OKのものの「未確認」の印を決定事項のK108から消し, `確認の記録.md`に書く. K109, K110はe2eで確かめたので確認のページに入れていない.
- **確認34(v0.2.30. MIPIの計算をK111の形に作り直した)の結果待ち(2026-12-04)**: https://claude.ai/artifact/Pazb4AtBohdFU1g9oFyvjN (元`dev/docs/check34-src/`). 帯の色(ライト, ダーク), 案内の行, 日本語入力, 会社の資料の表とMasked Writeを見る. 結果を受けたら, OKのものの「未確認」の印を決定事項のK111から消し, `確認の記録.md`に書く. 細かい所はK112.
- **返事待ち: v0.2.30(K111)の`main`を`wip/v1`へmergeする時期(2026-12-04)**: 別のセッションのcodex-loop `v1-kind-actions`が`wip/v1`の上で回っているので保留した. K111は`crates/app/src/win/mod.rs`の→のメニュー, `ext.rs`, `paint.rs`を変えたので, v1の→のメニュー(X17, X18)とぶつかる見込み. mergeしたら`wip/v1`でe2e(ケース24は`v1-e2e`にも入れる)を回す.
- **返事待ち: 紹介のページの動くデモ(ChatGPTに聞く)の文(2026-12-04)**: デモ(`dev/docs/demo-src/demo.js`の`chat`)はK105の動き(文を入れて開き, 自分で送る)のまま. 説明文の案をユーザーに見せた. 決まったら直し, `uv run tools/make-demo.py`でREADMEの動く画像も作り直す.
- **Windowsで確かめていないもの(v0.2.7)**: K71, K72, K73. 確認17より前の版で入れたもののうち確認16, 17で通っていないもの(K40〜K57の多く: 計算のモード, クリップボードの履歴, 選択した文字, 拡張, 設定画面の作り直し, ファイルの検索条件など)は, `dev/docs/handoff/確認の記録.md`の「HANDOFFから移した項目」(2026-11-28と2026-11-29の2つ)と決定事項の表で**Windowsでは未確認**の語を探して拾う.
- **消していないブランチ(2026-12-04)**: devの`probe-gpt-bg`(worktree `/home/maon/project/work/hikidashi-probe`)と`k108-e2e`(worktree `/home/maon/project/work/hikidashi-k108-e2e`. devのmainにmerge済み). 消すのはユーザーの了承を得てから(自動の判定で止められた).
- **確認のページの元**: 最新は確認34(元`dev/docs/check34-src/`). 確認33(K108)も結果待ち. 次の確認は`check35-src/`を作る.
- **返事待ち**: 書く窓のダークがおかしい件の写真.
- **Raspberry Piで画面を確かめる環境(K57)**: 2026-11-28には, Wineの環境(`~/.wine`)が見つからず使えなかった. 入れ方と, Windowsと違って見えるところは`dev/docs/handoff/確認の記録.md`の「HANDOFFから移した項目(2026-11-29)」.
- **気づいて未対応のもの**: WSLの拡張子のないファイルを開くと`open retry: … (error 5)`(既定のアプリがないためと見た). Hikidashiとwakudoriはexeだけなのでアプリの一覧に出ない(設定のアプリの「アプリを足すフォルダー」に足せば出る, と説明済み).
- **v1(拡張の仕組み)の実装中(2026-12-02)**: 決定はK89, X1〜X17. 設計は`dev/docs/05_v1の拡張の設計.md`(11章に作る順番). 進め方は`AGENTS.md`の「v1の作業」. コードはworktree `/home/maon/project/work/hikidashi-v1`(ブランチ`wip/v1`. `hikidashi-dev`にpush済み). v1のe2eは`v1-e2e`ブランチ(worktree `/home/maon/project/work/hikidashi-v1-e2e`). 11章の0(速さのテスト)と1(行に種類と値)は済んだ(2026-12-02. `wip/v1`の2aeec64. e2eのケース5, 9, 17, 21, 22と全ケース(6を除く), 検索の項目128件が通った). Windowsの実機では見ていない(見た目と動きは変えていないので, 試し版を出すときにまとめて見る). **今**: 11章の2(種類ごとの操作)をcodex-loopで実行中(計画`hikidashi-v1/.codex-loop/plan.md`, name `v1-kind-actions`. T1 core, T2 メニューと動かす, T3 動かすときの入力, T4 設定画面とEnterで開くソフト, T5 AIの答えの保存). 決定はX17〜X23, モック3つ(決定事項のX18, X20, X22). e2eのケース24〜27は`v1-e2e`. 済んだら確認のページに回すもの: 通知の吹き出しの見た目, ChatGPTに頼む文が貼れて送れるか(K108の渡し方), 日本語入力. 作るときに確かめること: Copilot CLIを対話なしで動かせるか, ConfluenceのAPIの回数の制限, AsanaのトークンとTeamsのワークフローが会社で使えるか(11章の終わり).
- **UIレビュー1の直し(K103. 2026-12-02)**: v0.2.27で出し, 確認31は全部OK.
- **返事待ちの提案**: 新しいファイルを一覧に足すのを差分にする件(`dev/docs/handoff/確認の記録.md`の経過の7.).
