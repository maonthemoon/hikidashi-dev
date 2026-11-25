# Hikidashiの強み(紹介文の土台)

2026-11-26に整理した. README, マニュアル, 紹介のページはこれに合わせる(wakudoriの`dev/POSITIONING.md`と同じ考え方). **読み手は, Windowsで日本語の仕事をしていて, PowerToysやRaycastなどのランチャーを使っている(使おうとしている)人**. 比べる相手は, PowerToysのコマンドパレット, Raycast(Windows版), Flow Launcher, Ueli.

## 一言
**ローマ字のまま, 日本語のファイルやフォルダーが見つかる.**(見出し. 2026-11-26にユーザーが6案から選び, 「日本語が見つかる」は変な日本語なので直した)
日本語のファイルも, もらったパスも, すぐ開くWindows用ランチャー.(READMEの1行, GitHubの説明文)

## 強み(訴える順)
| 順 | 強み | 比べた相手の公式の説明 | 根拠 |
|---|---|---|---|
| 1 | ローマ字のまま, 日本語のファイルやフォルダーを探せる(辞書で漢字に広げる. 入れるだけで効く. 窓を出すとIMEもオフ) | 4つとも記載なし. PowerToysとFlow Launcherにはピンイン(中国語)がある | B3, K5, J4. Windowsで確認済み |
| 2 | もらったパスを貼って開く(引用符, `/mnt/c/`, WSL, `%APPDATA%`, 共有フォルダー) | パスを打って開くのはどれもできる. 引用符, `/mnt/c/`は記載なし. Flowは環境変数のパスを開ける | H1, K18, K23. 確認済み |
| 3 | 見つからなければChatGPTへ. いつものブラウザーのChatGPTを使う(APIキーも追加の契約も要らない). 長い質問は整えて見ながら書ける | Raycastは自社のAI(有料プラン). Flowはプラグイン. PowerToysは`??`でWeb検索 | F4, K22, K27. 確認済み(1行と長い質問) |
| 4 | Box DriveとWSLも同じ入力欄. ふだんの一覧には混ぜず, `bx `, `w `で呼ぶ | Boxは4つとも記載なし. WSLはFlowにプラグイン | K18, K20, K24. 会社PCで確認済み(Boxは50,825件を0.8〜1.6秒で読む) |
| 5 | RFの計算(VSWR, リターンロス, リアクタンス, 共振, MIPI RFFE)と進数 | RaycastにもdBm→Wと進数がある(**dBmは独自ではない**). VSWR, 共振, RFFEは4つとも記載なし | K42, K52. 進数とRFは確認済み, MIPIは確認14の結果待ち |

- 安心材料(強みではなく「試すのも, やめるのも簡単」に置く): exe 1つ(約6MB), インストール・管理者権限・アカウントなし, 通信は辞書がないときの取得だけ(`net::get`を呼ぶのは`dict.rs`だけ), 無料のMIT. 作者のPCで1回の検索0.7ms, 表示31ms, メモリ20MB(2026-11-24, ファイル15,991件. **その後に機能を足したので, 出す前に`:stats`で測り直すとよい**).
- 強みにしない: あいまい一致, 学習, クリップボードの履歴, ダークモード, プロセスの終了, ブックマーク, 設定画面(どれかにはある).
- **強みの文に入れない(Windowsで未確認)**: 選択した文字で開く, スクリプト, JavaScriptの拡張, `--query`. 「ほかにできること」としてだけ書く.

## 弱み(隠さず書くもの)
- Boxの共有リンク(`/s/…`)は手元のファイルとして開けない(ブラウザーで開く). 手元で開けるのは`/file/<ID>`, `/folder/<ID>`のURLだけで, 受け取るのはほぼ共有リンク. **「BoxのURLを手元で開く」は強みにしない**(2026-11-26にユーザーの指摘で外した).
- 拡張を探して入れるストアがない. 拡張の数ではRaycastとFlow Launcherに及ばない.
- 名前だけを探す. ファイルの中身は探さない.
- ウィンドウの整列, ウィンドウの切り替え, 定型文, 単位と通貨の換算, 絵文字がない.
- AIの答えは窓の中に出ない(ブラウザーで開く). ChatGPTだけ. 開き方(`?q=`)は公開された約束ではなく, 変わると動かなくなることがある.
- ランチャーの窓の文字は英語だけ. 設定とトレイは日本語にできる.
- 署名がない(SmartScreen, スマートアプリコントロール). 自動更新がない. Windowsだけ.

## 比べた結果(公式の説明と, 公開されたソース. 2026-11-26に確かめた. 「記載なし」は「できない」ではない. 実機では比べていない)
| | PowerToys(コマンドパレット) | Raycast(Windows) | Flow Launcher | Ueli |
|---|---|---|---|---|
| 版 | 説明は2026-04-10版 | v2.14(2026-11-25) | v2.1.4(2026-09-20) | v9.29.1(2026-10-23) |
| ファイル検索 | 窓で`file `. 裏はWindows Search(ソースのOleDB. Runは説明に明記) | 自前の索引(ホーム). 中身はWindows Search | EverythingかWindows Search. 中身も | Everythingと`es.exe`を別に入れる |
| ローマ字で日本語 | 記載なし(ソースにピンインの照合がある) | 記載なし | 記載なし(ピンイン, IMEをオフにする設定はある) | 記載なし |
| パス | そのままのパス(ソースは`Path.Exists(query)`だけ) | 打つと「Open in File Explorer」 | 環境変数のパス | 記載なし |
| ChatGPT | 記載なし(`??`でWeb検索) | Quick AIを一致なしのときに使える(有料) | プラグイン2つ | 記載なし(独自のWeb検索は設定できる) |
| 計算 | 四則, 関数 | 単位, `30 dBm in watts`, 36進まで | 四則, 関数, 16進. 進数のプラグイン | mathjs, 単位 |
| クリップボードの履歴 | ある | 無料は3か月まで | プラグイン | 記載なし |
| 拡張 | .NETで作れる | ストア(多くの拡張がMacと共通) | プラグイン(C#, F#, Python, JavaScript, TypeScript) | 23個を同梱 |
| 入れ方 | PowerToysと一緒 | Store, winget | インストーラーか持ち運び版(約250MB) | Store, winget |
| 対応 | Windows 10 2004以降 | Windows 10 21H2以降 | Windows 10以降 | 記載なし. macOSとLinuxもある |
| 料金 | 無料 | 無料, AIは有料($10/月から) | 無料 | 無料 |

出どころ: [コマンドパレット](https://learn.microsoft.com/en-us/windows/powertoys/command-palette/overview), [PowerToys Run](https://learn.microsoft.com/en-us/windows/powertoys/run), [PowerToysのソース](https://github.com/microsoft/PowerToys/tree/main/src/modules/cmdpal), [Raycast Windows](https://www.raycast.com/windows), [FAQ](https://www.raycast.com/faq), [料金](https://www.raycast.com/pricing), [計算](https://manual.raycast.com/calculator), [ファイル検索](https://manual.raycast.com/file-search), [Quick AI](https://manual.raycast.com/ai/quick-ai), [変更履歴](https://www.raycast.com/changelog/windows), [Flow Launcher](https://github.com/Flow-Launcher/Flow.Launcher), [使い方のこつ](https://github.com/Flow-Launcher/docs/blob/main/usage-tips.md), [プラグイン](https://www.flowlauncher.com/plugins/), [Ueli](https://github.com/oliverschwendener/ueli), [Ueliのファイル検索](https://github.com/oliverschwendener/ueli/tree/main/docs/Extensions/FileSearch). Raycastのマニュアルの多くはMac版が前提.

## 書き方の決まり
- 「唯一」「初」「最軽量」と書かない. ローマ字での検索はMigemoを使うほかの道具(FenrirFS, Tascherなど)にもある.
- 相手の悪口は書かない. 相手のほうが向く使い方(拡張, 中身の検索, 窓の整列)も同じ表に書く. 確かめた時期を添える.
- 相手の名前は「こういう人にはこちらが向く」という文にだけ出す. 比べる表は公開しない(「記載なし」は実機で確かめていないため. 2026-11-26にユーザーが選んだ).
- 「窓」ではなく「ウィンドウ」, 「店」ではなく「ストア」と書く(2026-11-26. ユーザー).
- 製品のロゴは使わない.
- 具体例で書く(何を打つと何が出るか). 例の名前は架空のもの.
- 半年ほどたったら, 比べた表を確かめ直す(Raycastは毎週のように変わる).
