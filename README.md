# Hikidashi(引き出し)

Windows用の, 自分専用に作り込むランチャー. アプリ, ファイル, Chromeのブックマーク, 開いている窓, プロセスを1つの入力欄から探して開く. パスを貼れば開き, 見つからなければChatGPTに聞く.

## 使い始める

### 1. 取ってくる(非公開リポジトリ)

```bat
cd %USERPROFILE%
git clone https://github.com/maonthemoon/hikidashi.git
```

- 管理者として開いたPowerShellやコマンドプロンプトは`C:\Windows\System32`から始まり, そこでは`Permission denied`になる. 普通に開くか, `cd %USERPROFILE%`(PowerShellなら`cd $HOME`)で自分のフォルダーに移ってからcloneする.
- ログインを求められたら, ブラウザーでGitHubにログインする(Git for Windowsの画面が出る).
- ブラウザーのログインが使えないときは, ユーザー名に`maonthemoon`, パスワードにトークンを入れる. トークンはGitHubの Settings → Developer settings → Fine-grained tokens で, Repository accessを`hikidashi`だけ, Permissionsの Contents を Read-only にして作る.

### 2. 起動する

`bin\Hikidashi.exe`をダブルクリックする. ビルドは要らない(Raspberry Piで作ったexeが入っている).

- 自分を`%LOCALAPPDATA%\Hikidashi\Hikidashi.exe`に写してから, そちらで動く. なので, 動かしたまま`git pull`できる.
- 初めて起動すると, ホットキーを聞かれる. 使いたいキー(例: `Alt+Space`)を押す. 次に, Windowsと一緒に起動するかを聞かれる.
- タスクトレイにアイコンが出る. 右クリックで, ホットキーの変更, 自動起動の切り替え, 索引の作り直し, 設定, 終了ができる.
- 「スマート アプリ コントロールが安全でない可能性のあるアプリをブロックしました」と出たら, Windowsセキュリティ →「アプリとブラウザーコントロール」→「スマートアプリコントロールの設定」で「オフ」にする. 署名のないexeは個別に許可できない.

### 3. 更新する

```bat
git pull
```

そのあと`bin\Hikidashi.exe`をもう一度ダブルクリックする. 動いている古いものが終わり, 新しいものに置き換わる.

## 使い方

| 操作 | 起きること |
|---|---|
| ホットキー | 窓を出す. もう一度押すと隠れる. 前回の入力が全選択で残る |
| 文字を打つ | アプリ, ファイル, ブックマーク, Windowsの設定などをまとめて探す. 飛び飛びでもよい(`pwpt`でPowerPoint). ローマ字で日本語の名前も探せる(`kaigi`で会議) |
| `a ` `f ` `b ` `k ` `w ` | 先頭に付けると, アプリ, ファイル, ブックマーク, kill, 窓だけを探す. `Backspace`で戻る |
| パスを貼る | そのファイルやフォルダーが1行目に出る. `Enter`で開く |
| `Enter` | 選んだものを開く. 見つからなければChatGPTに聞く |
| `Shift+Enter` | 常にChatGPTに聞く |
| `Ctrl+Enter` | 常にGoogleで検索する |
| `Ctrl+Shift+Enter` | 管理者として実行する |
| `Tab` | 開き方を選ぶ(入っているフォルダーを開く, パスをコピー, VS Codeで開くなど) |
| `↑` `↓` | 選ぶ. 入力欄が空のときの`↑`は, 前に打った文字を呼び出す |
| `Esc` | 隠す(Tabのメニューなら戻る) |
| `:stats` | ファイルの件数, メモリ, 検索と表示にかかった時間を出す |

計算もできる: `0x1F`(16進数・10進数・2進数), `10dBm`, `3dB`, `x2`, `vswr 1.5`, `rl 20`, `10nH@2.4GHz`, `1pF@2.4GHz`, `10nH 1pF`(共振周波数). `Enter`でコピーする.

## 設定

トレイの`Settings`で`%APPDATA%\Hikidashi\config.toml`がメモ帳で開く. 保存するとすぐ反映される. 書き方はファイルの中のコメントにある. 社内のURLやパスはここに書き, リポジトリには入れない.

同じフォルダーに, 学習(`learn.tsv`), 入力の履歴(`history.txt`), ホットキー(`state.txt`), 動きの記録(`hikidashi.log`)ができる.

## PoC(計測)

索引の作り方を決めるための計測. 手順は`docs/02_PoCの手順.md`.

## 開発者向け

- Rust + Win32. Raspberry Piで`x86_64-pc-windows-gnu`向けにクロスコンパイルする. `tools/build-exe.sh`でテストを通し, `bin/Hikidashi.exe`を作る.
- `crates/core`: 検索, 並び順, 計算など, Windowsに依存しない部分(`cargo test`で確かめる). `crates/app`: 画面とOSの部分.
- ローマ字で日本語を探すための辞書(`dict/`)はGPL. リポジトリが非公開の間だけ同梱している.
- 開発の記録は`HANDOFF.md`, 検討の経緯は`docs/`.
