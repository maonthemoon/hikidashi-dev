# Hikidashi(引き出し)

Windows用の, 自分専用に作り込むランチャー(作成中). 今はPoC(計測)の段階.

## PoCの確認手順

自宅のWindowsと会社PCの両方で行う. 1〜3で15〜30分ほど(Boxの件数による).

### 1. 取ってくる(非公開リポジトリ)

```bat
git clone https://github.com/maonthemoon/hikidashi.git
```

- 管理者として開いたPowerShellやコマンドプロンプトは`C:\Windows\System32`から始まり, そこでは`Permission denied`になる. 普通に開くか, `cd %USERPROFILE%`(PowerShellなら`cd $HOME`)で自分のフォルダーに移ってからcloneする.
- ログインを求められたら, ブラウザーでGitHubにログインする(Git for Windowsの画面が出る).
- ブラウザーのログインが使えないときは, ユーザー名に`maonthemoon`, パスワードにトークンを入れる. トークンはGitHubの Settings → Developer settings → Fine-grained tokens で, Repository accessを`hikidashi`だけ, Permissionsの Contents を Read-only にして作る.
- 会社PCでcloneできたかどうかも結果として送る(I3).

更新は`git pull`.

### 2. 計測用のexeを作って動かす

1. `build-probe.cmd`をダブルクリックする. `bin\HikidashiProbe.exe`ができる.
2. `bin\HikidashiProbe.exe`をダブルクリックし, Enterで始める.
3. 途中で2つ聞かれる.
   - Boxの変更監視テスト: Enterを押してから, Explorerで Box の中のどれかのファイルの名前を変え(元に戻してよい), Enterを押す.
   - ChatGPTのテスト: `y`でChromeが開く. 質問が自動で送られたかを番号で答える(会社PCではぜひ試す).
   - 「スマート アプリ コントロールが安全でない可能性のあるアプリをブロックしました」と出たら, Windowsセキュリティ →「アプリとブラウザーコントロール」→「スマートアプリコントロールの設定」で「オフ」にする. 署名のないexeは個別に許可できない. Windowsの版によっては, 一度オフにすると入れ直さないとオンに戻せない.
4. 終わると`bin\report_<日時>.txt`ができる. 中身を貼り付けて送る.

レポートには件数と時間だけが入る. ファイル名やフォルダー名, 社内のサーバー名は入らない.

Boxの場所が`C:\Users\<自分>\Box`でないときは, コマンドプロンプトで場所を指定する.

```bat
bin\HikidashiProbe.exe --box "D:\Box"
```

ほかのオプション: `--wsl <パス>`(WSLのホーム), `--minutes <分>`(1か所の打ち切り時間. 既定10分), `--no-box`, `--no-wsl`.

### 3. WSLの中でも測る

WSLのターミナルで, cloneしたフォルダーのスクリプトを動かし, 出力を送る.

```sh
bash /mnt/c/Users/<自分>/<cloneした場所>/hikidashi/tools/wsl-scan.sh
```

## 開発者向け

- C# 5 + .NET Framework 4.8. Windows標準の`csc.exe`でビルドする(SDKは不要).
- 開発の記録は`HANDOFF.md`, 検討の経緯は`docs/`.
