# 辞書

- `SKK-JISYO.L.utf8`: ローマ字で日本語を探す(Migemo. B3)ための辞書. [skk-dev/dict](https://github.com/skk-dev/dict)の`SKK-JISYO.L`(EUC-JP)をUTF-8に変えたもの(2026-11-23に取得).
- ライセンスはGPL(ファイルの先頭を参照). リポジトリが非公開の間だけ置く(K5). exeには入れない. exeは初めて起動したときに取ってくる(K33). ここにあるのは速さを測る例(`crates/core/examples`)のため.
- 取り直すとき: `curl -s https://raw.githubusercontent.com/skk-dev/dict/master/SKK-JISYO.L | iconv -f EUC-JP -t UTF-8 > dev/dict/SKK-JISYO.L.utf8`
