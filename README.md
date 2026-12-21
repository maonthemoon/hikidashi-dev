# Hikidashi v1 試し版

v1(拡張の仕組み)の試し版を置くブランチです. ソースは`wip/v1`にあり, 作ったときの`wip/v1`のcommitはcommitメッセージに書いてあります.

## 入れ方

どちらかで入れます. 中身は同じです.

- ZIP: ブラウザーで https://github.com/maonthemoon/hikidashi-dev/raw/v1-preview/Hikidashi-v1-preview.zip を開いて落とし, 好きなフォルダーに展開します. 更新は, 試し版を終了してから落とし直して上書きします.
- git: PowerShellで次を打つと, ユーザーフォルダーの`hikidashi-v1`に入ります. 更新は, 試し版を終了してからそのフォルダーで`git pull`します.

  ```powershell
  git clone -b v1-preview --single-branch https://github.com/maonthemoon/hikidashi-dev.git "$env:USERPROFILE\hikidashi-v1"
  ```

起動したままだとexeを置き換えられないので, 更新の前に試し版をトレイから終了します.

## 中身

ZIPの中とこのブランチは, リリースのZIPと同じ置き方です.

- `bin\Hikidashi.exe`: 本体. これを起動します.
- `data\SKK-JISYO.L`: ローマ字で漢字を探す辞書(GPL. 使用条件は`data\SKK-JISYO.L-COPYING.txt`). exeの1つ上の`data`から読みます.
- `docs\manual.html`: トレイのManualと`Alt+M`で開くマニュアル(v1の内容).
- `LICENSE`, `THIRD-PARTY-NOTICES.txt`: Hikidashiと, 使っているライブラリの使用条件.
- `Hikidashi-v1-preview.zip`: 上のファイルをまとめたもの.

## 動き

- データ: 試し版は, いつものHikidashi(v0.2系)と同じ`%APPDATA%\Hikidashi`と`%LOCALAPPDATA%\Hikidashi`を使い, v0.2系と入れ替えて試します. 並べて起動はしません. 試す前に, v0.2系をタスクトレイのメニューの`Quit`で終了してください.
- v0.2系の設定, ホットキー, 学習, 履歴をそのまま読みます. 設定を書き換える前に, 今の`config.toml`を`config.toml.bak-v0`に控えます.
- v0.2系に戻すときは, 試し版を`Quit`で終了し, `%APPDATA%\Hikidashi`の`config.toml`を消して`config.toml.bak-v0`の名前を`config.toml`に変えてから, v0.2系を起動します. 試し版で変えた設定は戻りません.
