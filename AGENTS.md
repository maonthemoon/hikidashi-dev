# Hikidashi

Windows向けの, 自分専用に作り込むランチャー(アプリ起動, ファイル検索, Chromeのブックマーク, Google, ChatGPT, プロセスkill など).

- セッションを始めたら, まず`HANDOFF.md`を読む. 決定事項・回答待ちの項目・次にやることはそこにある.
- 決定があるたびに`HANDOFF.md`を更新する.
- 開発はRaspberry Pi(Linux)で行い, Windowsでのビルドと動作確認は自宅のWindowsと会社PCで行う. こちらではWindowsでの動作確認ができない.
- C# 5 + .NET Framework 4.8(WinForms). Windows標準の`csc.exe`でビルドするので, C# 5の文法で書く(文字列補間, `?.`, `nameof`, 式形式のメンバーなどは使わない). 外部のライブラリ(NuGet)は使わない.
- Raspberry Piでは, .NET 8 SDKのRoslyn(`-langversion:5`)とnet48の参照アセンブリでコンパイルを確かめる(手順は`HANDOFF.md`).
- リポジトリは非公開だが, 配る可能性があるので会社の情報(社内ホスト名, 社内のURL, 人の名前など)は入れない. 社内のパスなどは設定ファイル(`%APPDATA%`)に書く.
- 仕様の確認では, 抽象的な機能名ではなく「何を押すと何が起きるか」の具体例で聞く.
- 画面のデザインはwakudori(`~/project/work/wakudori`)と同じ`anthropic-html`のライトテーマ. wakudoriのコード(ホットキー登録, 常駐, 自動起動, `Theme.cs`など)は流用してよい(同じ作者, MIT).
