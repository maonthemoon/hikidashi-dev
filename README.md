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
- `docs\manual.html`: トレイのManualと`Alt+M`で開くマニュアル. v1のマニュアルはまだ書いていないので, 中身はv0.2系のものです.
- `LICENSE`, `THIRD-PARTY-NOTICES.txt`: Hikidashiと, 使っているライブラリの使用条件.
- `Hikidashi-v1-preview.zip`: 上のファイルをまとめたもの.

## 動き

- データ: 試し版は`%APPDATA%\Hikidashi-v1`と`%LOCALAPPDATA%\Hikidashi-v1`を使います. v0.2系(`%APPDATA%\Hikidashi`)とは別なので, v0.2系と並べて起動できます.
- 初めて起動したとき, v0.2系の`config.toml`, `learn.tsv`, `history.txt`, `snapshots.json`, `extensions\`, `scripts\`を試し版のフォルダーに写します. 写すのは一方向で, v0.2系には書き戻しません.
- 選んだ文字で開くキー(既定`Ctrl+Alt+Space`)は設定のまま写すので, v0.2系が動いていると, 試し版は起動のたびに`Selection hotkey ... is used by another app`を出します.
