# Hikidashi

Windows向けの, 自分専用に作り込むランチャー(アプリ起動, ファイル検索, Chromeのブックマーク, Google, ChatGPT, プロセスkill など).

- セッションを始めたら, まず`HANDOFF.md`を読む. 決定事項・回答待ちの項目・次にやることはそこにある.
- 決定があるたびに`HANDOFF.md`を更新する.
- 開発はRaspberry Pi(Linux)で行い, Windowsでのビルドと動作確認は自宅のWindowsと会社PCで行う. こちらではWindowsでの動作確認ができない.
- 本体はRust + Win32(2026-11-23に決定. I1). Raspberry Piで`x86_64-pc-windows-gnu`向けにクロスコンパイルする(手順は`HANDOFF.md`). 使うクレートはMicrosoft公式の`windows`と, 設定などの読み取り用の`serde`, `toml`, `serde_json`(2026-11-23に了承. K4)に絞り, 増やすときはユーザーに確認する. 画面はGPUで描く仕組みを使わず, 入力欄はWindows標準のテキストボックス(日本語入力のため).
- 検索・並び順・計算など画面とOSに頼らない部分は, Windowsに依存しない別のクレートに分け, Raspberry Piの`cargo test`で確かめる.
- PoCの計測用exe(`probe/`)だけはC# 5 + .NET Framework 4.8. Windowsの`csc.exe`でビルドするので, C# 5の文法で書き, 外部のライブラリは使わない. Raspberry Piでは.NET 8 SDKのRoslyn(`-langversion:5`)とnet48の参照アセンブリでコンパイルを確かめる.
- リポジトリは非公開だが, 配る可能性があるので会社の情報(社内ホスト名, 社内のURL, 人の名前など)は入れない. 社内のパスなどは設定ファイル(`%APPDATA%`)に書く.
- 仕様の確認では, 抽象的な機能名ではなく「何を押すと何が起きるか」の具体例で聞く.
- 画面のデザインはwakudori(`~/project/work/wakudori`)と同じ`anthropic-html`のライトテーマ. wakudori(C#)のコード(ホットキー登録, 常駐, 自動起動, `Theme.cs`など)は, 考え方や色の値を流用してよい(同じ作者, MIT).
