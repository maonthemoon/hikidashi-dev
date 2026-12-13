# Hikidashi

Windows向けの, 自分用に作り込みつつ人にも配るランチャー(アプリ起動, ファイル検索, Chromeのブックマーク, Google, ChatGPT, プロセスkill など).

## リポジトリの構成(K31, K34. wakudoriと同じ)
- ルート(`hikidashi/`)は公開リポジトリ`hikidashi`. 配るソフト(ソース, ビルド, 道具)と説明(README, マニュアル, LICENSE, `THIRD-PARTY-NOTICES.txt`)だけを入れる.
- `dev/`はリポジトリ`hikidashi-dev`(2026-12-11から公開. Actionsの無料の枠のため. X54. 入れ子. 公開リポジトリからは`.gitignore`で外している). 開発用の文書(`HANDOFF.md`, `SPEC.md`, `AGENTS.md`, `dev/docs/handoff/`, 検討メモ, 確認のページ), `dev/probe/`, `dev/dict/`, 確認用のexe(`dev/bin/Hikidashi.exe`)はここにある. 2026-11-24までの履歴(ソースを含む)もここに残っている.
- ルートの`HANDOFF.md`, `SPEC.md`, `AGENTS.md`は`dev/`へのリンク, `CLAUDE.md`は`AGENTS.md`へのリンク(どれもignore).
- 開発用の文書の変更は`dev/`のリポジトリにcommitする(`git -C dev ...`). ソースの変更はルートのリポジトリにcommitする. 開発用の文書を公開リポジトリに入れない(`git add -f`しない).
- `./tools/build-exe.sh`は`cargo test`, マニュアル(`docs/index.html`)の生成, `x86_64-pc-windows-gnu`向けのビルドを順に行い, exeを`out/Hikidashi.exe`に出す(Raspberry Piでの確かめ用. commitしない). 公開側の`bin/Hikidashi.exe`はリリースの版だけで, `v`のタグのあとActionsが差し替えるcommitを`main`に積む. 次に作業を始める前に`git pull`する.
- 会社PCは公開の`hikidashi`だけをcloneし, その`bin\Hikidashi.exe`で確かめる(K61. 2026-11-26から. `hikidashi-dev`はpullしない). Windowsで確かめたい直しは, 版(`Cargo.toml`の`version`)を上げて`v`のタグでリリースし, 会社PCで`git pull`してもらう(wakudoriと同じ). 確認のページは, 確かめる版の番号を書く.
- 確認のページの作り方: 元`dev/docs/check-latest-src/index.html`(v0.2系. v1は`dev/docs/check-v1-latest-src/index.html`)を`uv run ~/.claude/skills/anthropic-html/scripts/build_html.py`で1ファイルにし, CSSのコメントの他社名を消して(`tools/build-manual.sh`と同じ処理), `Artifact`で出す(v0.2系は確認(最新) https://claude.ai/artifact/9ED5BrTC7x1UWHGLT4f1HA をいつも出し直す. v1はv1の確認(最新) https://claude.ai/artifact/Gtiqfm15FRzcP9aQQdyHma をいつも出し直す. 新しいセッションでは先に`read`). 試す文はコピーボタンで渡し, PCの切り替えは付けない.

- セッションを始めたら, まず`HANDOFF.md`だけを読む(今の状態と次にやること. 短く保つ). 決定の経緯, 確認の記録, 会話の記録は`dev/docs/handoff/`にあるので, 必要なときに番号や語で`grep`して部分だけ読む(全部は読まない. context節約のため).
- 決定があるたびに`dev/docs/handoff/決定事項.md`の3章の表に1行足し, `HANDOFF.md`の「今の状態と次にやること」を直す. 仕様が変わったら`SPEC.md`, `README.md`, マニュアル(`docs/manual-src/index.html`)も直す. 済んだことは`dev/docs/handoff/確認の記録.md`の終わりに移す.
- セッションの終わりに`dev/docs/handoff/会話の記録.md`に1行足す.
- 開発はRaspberry Pi(Linux)で行う. Windowsでの動作確認は, 会社PCでしか分からないこと(会社のデータ, Outlook, Box, プロキシ, 会社の制限)は会社PCで, 画面, 操作, 日本語入力, 拡張や設定画面の流れは自前のWindowsのPCで行う(X62. 2026-12-14から). 自前のPCは, raspiからTailscaleとSSH(鍵`~/.ssh/id_ed25519_winpc`)でつなぎ, タスクスケジューラーでログインしている画面の側にスクリプトを起動させて動かす(SSHのセッションからはキー送りと画面撮りが効かないため). 確かめる間は, 自前のPCはログインしたままで画面をロックしない.
- 本体はRust + Win32(2026-11-23に決定. I1). Raspberry Piで`x86_64-pc-windows-gnu`向けにクロスコンパイルする(`./tools/build-exe.sh`). 使うクレートはMicrosoft公式の`windows`と, 設定などの読み取り用の`serde`, `toml`, `serde_json`(2026-11-23に了承. K4)と`rusqlite`(bundled. K18), JavaScriptの拡張を動かす`rquickjs`(K41), 設定の書き出しと読み込みの`zip`(v1. X53)に絞り, 増やすときはユーザーに確認する. `windows`の機能を足すのはよい. 依存を変えたら`uv run tools/make-notices.py`で`THIRD-PARTY-NOTICES.txt`を作り直す. 画面はGPUで描く仕組みを使わず, 入力欄はWindows標準のテキストボックス(日本語入力のため).
- Windowsの部分(`crates/app`)を変えたら, `./tools/build-exe.sh`か`cargo build --release --target x86_64-pc-windows-gnu -p hikidashi`でビルドを確かめる. ワークスペースの既定のビルド対象(`default-members`)はcoreとextだけなので, `-p`なしの`cargo build`ではアプリ本体のエラーが出ない(2026-11-30. K91でActionsのビルドが落ちた).
- 検索・並び順・計算など画面とOSに頼らない部分は, Windowsに依存しない別のクレートに分け, Raspberry Piの`cargo test`で確かめる.
- RFの計算(`crates/core/src/calc.rs`の`rf`まわり)を変えたら, `dev/tools/check-rf/run.sh`でscikit-rfと突き合わせる(K64. 最後が`NG 0`なら一致). 新しい入力の形を足したら, `check_rf.py`の表にもケースを足す.
- PoCの計測用exe(`dev/probe/`)だけはC# 5 + .NET Framework 4.8. Windowsの`csc.exe`でビルドするので, C# 5の文法で書き, 外部のライブラリは使わない. Raspberry Piでは.NET 8 SDKのRoslyn(`-langversion:5`)とnet48の参照アセンブリでコンパイルを確かめる.
- 公開リポジトリにも`dev/`にも, 会社の情報(社名, 社内ホスト名, 社内のURL, 人の名前など)は入れない. 社内のパスなどは設定ファイル(`%APPDATA%`)に書く.
- 仕様の確認では, 抽象的な機能名ではなく「何を押すと何が起きるか」の具体例で聞く.
- 直し方や仕様の案を出して返事を待っているときは, ユーザーが症状や事情を補足しても了承とは取らない. 補足に合わせて案を出し直し, また返事を待つ. 実装とリリースは「進めて」などの返事をもらってから始める(2026-12-08. K114は返事の前に実装してv0.2.32まで出し, 方針が変わってK115で作り直した).
- 画面のデザインはwakudori(`~/project/work/wakudori`)と同じ`anthropic-html`のライトテーマ. wakudori(C#)のコード(ホットキー登録, 常駐, 自動起動, `Theme.cs`など)は, 考え方や色の値を流用してよい(同じ作者, MIT).
- READMEと紹介のページの動く画像は, 必ず`uv run tools/make-demo.py`で作る(一時フォルダーの写しを使わない). ロック待ちがあるので, バックグラウンドで動かす(4枚で約6分).

## 画面と操作を変えるときの進め方(2026-11-28. wakudoriと同じ)
- 画面や操作を足す・変えるときは, 先にスキル`ui-mock`で動くモックを作り, 見た目と操作感を軸ごとのA/B/Cで選んでもらってから実装する. 選んだ案とモックのリンクは決定事項に書く.
- 実装は, 2つ以上の作業に分かれる大きさならcodex-loopを使うかを一言で提案する(モックと選んだ案を計画に入れる). 小さな直しは自分で行う.
- 作業ブランチは`wip/<内容>`の名前で, `hikidashi-dev`(公開リポジトリのリモート`dev`)にだけ送る(`git push dev <ブランチ>:wip/<内容>`). 公開リポジトリ(`origin`)には`wip/`も作業ブランチも送らない. `dev`にタグは送らない. 済んだら`git push dev --delete wip/<内容>`.
- e2e(スキル`windows-e2e`): `dev/tests/e2e/e2e.ps1`と`dev/.github/workflows/e2e.yml`. `gh workflow run e2e.yml -R maonthemoon/hikidashi-dev -f ref=wip/<内容>`で動かす(`wip/`はこのリポジトリから, それ以外は公開リポジトリから取ってビルドする). キーや画面の動きを変えたら`e2e.ps1`に確認を足す. 回すのは変えた所とその影響を受ける所のケースだけにし(`-f cases=2,5,14`. 空なら外のサービスに頼るケース6, 23(ChatGPT)と, 日本語入力を入れるケース29(入れるのに約10分)を除いて全部, `all`なら全部), 全部はmergeの前に1回だけ回す. ケース6はChatGPTとの連携を変えたときとリリースの前に回す(K97). 結果は`FAIL`の行と画像(`gh run download <id> -R maonthemoon/hikidashi-dev -n e2e-screens`)だけを見る. `hikidashi-dev`は公開なので, Actionsの枠は気にしなくてよい(X54). e2eで確かめたことと実機でしか確かめられないこと(日本語入力, ChatGPTやOutlookとの連携, 会社PCの制限)は分けて報告する.
- e2eのテストの待ち方(2026-12-09. `v1-e2e`のe2eだけ. `main`のe2eはまだ): 決まった時間の`Start-Sleep`は, 起きないことを確かめるときと画面を撮る前だけに使い, ほかは済んだしるしを`Wait-Until`で待つ. 全ケースの1回のうち約8割が決まった待ちだった. 打ってから検索の結果を見るときは`Type-Wait "字" 最長ミリ秒`を使う(検索のログ`search_log`に打った字の行が出て, ログが止まったら進む. 出なければ最長まで待つ). 設定の`[files]`などを変えると索引とアプリの一覧を作り直し, アプリの一覧は最大2秒ほど遅れて届いて一覧を出し直すので, 選んだ行や初めての確かめが戻る. `Set-V1Config`はアプリの一覧が届くまで待つ. 結果の終わりの`TIME`の行に, 待った場所(ファイル:行)とケースごとの時間が出る(`S`は決まった待ち, `W`は`Wait-Until`).
- UIのレビュー用の撮影(2026-12-02): `dev/tests/e2e/ui-tour.ps1`は判定をほとんどせず, 初めての起動から主な場面をライトとダークで撮って回る(約80枚). `gh workflow run e2e.yml -R maonthemoon/hikidashi-dev -f ref=main -f script=ui-tour.ps1`で動かし, 画像は同じく`e2e-screens`. 画面を大きく変えたあとのUIのレビューで使う.
- codex-loopでe2eを回すとき(K84から): e2eのケースは司令塔がdevの別のworktreeのブランチ(例: `mode-ring-e2e`)に書いてpushする(`dev/`のチェックアウトのブランチは変えない. 並行する作業とぶつからないため). `plan.md`のヘッダは`- e2e: E2E_FIELDS="cases={cases}" E2E_REF_INPUT=ref E2E_WORKFLOW_REF=<そのブランチ> bash ~/.claude/skills/windows-e2e/scripts/remote-e2e.sh dev {branch} e2e.yml e2e`と, `- e2e_test: git -C <e2eのworktree> diff <書き始める前のcommit>..<そのブランチ> -- tests/e2e`(司令塔が書いたケースをレビューに見せる. 書かないとcodex-loopの`start`が止まる)にし, 計画全体の注意に「e2eのテストは司令塔が別に書く」と書く. 作業ごとに`- e2eのケース:`を書く(coreだけを変える作業は`なし`). 全作業のあとの1回はcodex-loopが回す(K97). e2e用のブランチは, コードの元(`plan.md`の`base`)と同じ時点のdevから作る. まだ`base`に入っていない作業(例: 別のブランチのK番号)のe2eのケースが入っていると, 関係ないケースで落ちる(K84のT1で, `main`に入っていなかったK86のケース9が落ちた). そういう作業があるときは, `base`をその作業のブランチにするか, そのケースを入れる前のdevからe2e用のブランチを作る.
- 実機(会社PC)での確認は, e2eが通ってから版を上げてリリースし, 確認のページで行う.
- リリースしたら, 頼まれなくても同じ作業の中で, 確認(最新)のページ(元`dev/docs/check-latest-src/`)を出し直す(2026-11-30. ユーザーの指示. 2026-12-09から版ごとに新しいページを作らず, 1つのページを出し直す. K118). 見出しの版をその版にし, 結果をもらってOKになった項目は外し, まだの項目は残し, 新しい項目を足す. 区分の見出しに, どの決定の確認かを書く. 入れるのは実機でまだOKになっていないものだけ: 前に出し直したあとに入れた変更と, 前の確認でNG, 気になる, 試せない, 見ていないだったもの. 一度OKになった機能は入れない(あとで直したときは, 直した所だけを入れる). テスト(`cargo test`, 検索の項目`dev/tests/search/`)やe2eで確かめた内容も入れない(2026-12-01. ユーザーの指示. 例: 版の表示, 決めた並び順になるか). 入れるのは, 会社PCの本物のデータ, 速さ, 日本語入力, ChatGPTやOutlookとの連携, 会社PCの制限など, 実機でしか分からないことだけ. 版を確かめる項目も作らない. どれがまだかは, 決定事項の表の「Windowsの実機では未確認」と`dev/docs/handoff/確認の記録.md`で見る. テストとe2eで確かめたことは, ページの初めに1行でまとめるだけにする. 結果を受けたら, OKになったものの「未確認」の印を消し, 結果を`確認の記録.md`に書く.

## v1の作業(2026-12-01から. X1)
- **v0.2系はv0.2.43で開発を止めた(2026-12-12. K126)**. バグがあってもv0.2系は直さず, リリースもしない. バグの直しも含め, 以後の作業はv1で行う. 下のv0.2系についての決まり(`main`で直してリリース, `wip/v1`へ取り込む)は, 止めた時点までのもの.
- dupin(GPL-3.0)は考え方だけを参考にする(J1). コード, 文書の文, ファイルの形(試しの例の書式など)を写さず, 自分で決める. 大きな作業のあとは`dev/tools/check-dupin/run.sh`で照合する(2026-12-07. ユーザー: 「一緒のものは使わないように」).
- v1の設計の決定は, `K`ではなく`X`の番号(X1, X2, ...)で`dev/docs/handoff/決定事項.md`の3章の表に足す. v0.2系の作業を別のセッションが同時に進めていて, `K`の番号が重なったため(2026-12-01).
- v1(拡張の仕組み. 設計は`dev/docs/05_v1の拡張の設計.md`)は, 検証できるまでリリースしない. v0.2系のリリースと混ぜない.
- v1の作業は, `hikidashi-dev`の`wip/v1`ブランチにまとめる(`git push dev <ブランチ>:wip/v1`). 小さな作業は`wip/v1-<内容>`で作り, 済んだら`wip/v1`にmergeする. `wip/v1`は公開リポジトリの`main`にmergeせず, `origin`にpushしない. v1のコードにタグを打たない(試し版はタグではなく`v1-preview`ブランチで渡す. 下の項目).
- v0.2系の直しとリリースは今までどおり`main`で行う. `main`の変更は`wip/v1`にmergeして取り込む. 逆向き(`wip/v1`から`main`)はv1.0.0を出すときだけ.
- v0.2系の直しを取りこぼさないため: v0.2系をリリースしたら, 同じ作業の中で`main`を`wip/v1`にmergeし, `wip/v1`でe2eを回す. 衝突を直すときは, 直しの元のcommitと決定の番号を見て, v1の作りの中に同じ直しを入れ直す. v0.2系の直しにはできるだけe2eのケースを足す(v1で消えたら落ちるように). v1の試し版を出す前とv1の作業を始めるときに, `git log --oneline wip/v1..main`が空であることを確かめる.
- v1の試し版は, 公開リポジトリにタグを打たず, `hikidashi-dev`の`v1-preview`ブランチ(orphan. リリースのZIPと同じファイル(`bin/Hikidashi.exe`, `data/`の辞書, `docs/manual.html`, 使用条件)と, それをまとめた`Hikidashi-v1-preview.zip`, `README.md`)で会社PCに渡す(X8, X45, X57). 作るときは`dev/tools/build-v1-preview.sh N`(版`1.0.0-preview.N`. devにpushした`wip/v1`からビルドし, 版は一時的なworktreeの中だけで変えて`wip/v1`にはcommitしない. チェックアウトは`/home/maon/project/work/hikidashi-v1-preview`). 元の`wip/v1`はe2eが通ったcommitにする. 会社PCは, ZIP(`https://github.com/maonthemoon/hikidashi-dev/raw/v1-preview/Hikidashi-v1-preview.zip`. 名前は版によらず同じ)を落として展開するか, `hikidashi-dev`の`v1-preview`だけを別のフォルダーにcloneして`git pull`する(`hikidashi-dev`は2026-12-11から公開なので, Windowsのgitでログインなしでcloneできる. 手順は`dev/docs/05_v1の拡張の設計.md`の10章). 試し版(版に`-`が付く)は`%APPDATA%\Hikidashi-v1`を使い, v0.2系と同時に動く. 試し版を出したら, 同じ作業の中でv1の確認(最新)(元`dev/docs/check-v1-latest-src/`)を出し直す. 決まりはv0.2系の確認(最新)と同じ(見出しの版を直し, OKになった項目は外し, まだの項目は残し, 新しい項目を足す. 区分の見出しにどの決定の確認かを書く. X46).
- `wip/v1`のe2eは`gh workflow run e2e.yml -R maonthemoon/hikidashi-dev --ref v1-e2e -f ref=wip/v1`で回す. v1だけにあるケース(例: ケース`v22`. `menu:`のログを見る)は番号に`v`を付け(`main`のケースの番号と重ならないため. X24),, devの`main`ではなく`v1-e2e`ブランチに置く(`main`のe2eはv0.2系のコードで回り, v1のケースが落ちるため). worktreeは`/home/maon/project/work/hikidashi-v1-e2e`. devの`main`のe2eが変わったら`v1-e2e`に`main`をmergeする(v0.2系の直しを`wip/v1`に取り込むときに一緒に). codex-loopの`plan.md`のヘッダは`E2E_WORKFLOW_REF=v1-e2e`にする.
