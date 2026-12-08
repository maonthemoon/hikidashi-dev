# Hikidashi v1 試し版

v1(拡張の仕組み)の試し版のexeだけを置くブランチです. ソースは`wip/v1`にあり, exeを作ったときの`wip/v1`のcommitはcommitメッセージに書いてあります.

- 起動: `bin\Hikidashi.exe`.
- 更新: 試し版を終了してから`git pull`します. 起動したままだとexeを置き換えられません.
- データ: 試し版は`%APPDATA%\Hikidashi-v1`と`%LOCALAPPDATA%\Hikidashi-v1`を使います. v0.2系(`%APPDATA%\Hikidashi`)とは別なので, v0.2系と並べて起動できます.
- 初めて起動したとき, v0.2系の`config.toml`, `learn.tsv`, `history.txt`, `snapshots.json`, `extensions\`, `scripts\`を試し版のフォルダーに写します. 写すのは一方向で, v0.2系には書き戻しません.
- 選んだ文字で開くキー(既定`Ctrl+Alt+Space`)は設定のまま写すので, v0.2系が動いていると, 試し版は起動のたびに`Selection hotkey ... is used by another app`を出します.
