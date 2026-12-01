# 初めてランチャーを使う会社員の立場でのレビュー

立場: エクスプローラーとスタートメニューでファイルやアプリを開いてきた会社員. ランチャーは初めて. 同僚に勧められて入れた. READMEは「インストール」と「使い方」の表を一度読んだ程度.

重さの順に並べる.

## 1. 見つからない語をEnterすると, そのままChatGPTに送られる

- 画像: `16_T14_見つからない.png`, `17_T15_文章を打った.png`, `66_D06_見つからない(ダーク).png`
- 起きること: ファイル名を打ち間違えたり, 探す範囲の外のファイル名を打ったりすると, 1行だけの一覧になる. 1行目は打った文字, 2行目は`No results · Ctrl+Alt+Enter for Google`, 右端は`ChatGPT`. この行が選ばれた形なので, いつもの癖で`Enter`を押すと, ブラウザーでChatGPTが開き, 打った文字が質問として送られる(READMEの表「一致がなければChatGPTに聞く」).
- 困ること: 画面には「Enterで送る」と書いていない. 右端の`ChatGPT`は種類の名前と同じ場所にあるので, 「ChatGPTというファイルの種類」程度にしか読めない. 会社員が打つのは案件名, 取引先名, 人の名前を含むファイル名なので, 社外のサービスに社内の名前を送ってしまう. 会社によっては規則違反になり, 取り消せない. また, なぜ見つからないか(探すフォルダーの外, 名前の打ち間違い)の手がかりがなく, 次に何をすればよいか分からない.
- 重さ: 高
- 直し方の案:
  - 2行目を`No files or apps found · Enter asks ChatGPT · Ctrl+Alt+Enter for Google`にし, 送ることを文で書く. 初めて送るときだけ「打った文字をChatGPTに送ります. よいですか」と1回聞く.
  - 2行目か一番下の行に`Searching: C:\Users\<名前> · add folders in Settings > Search`のように, 探した範囲と広げ方を出す(`56_T48_設定の区分4.png`では初めの範囲はユーザーのフォルダーだけで, 共有フォルダーは入っていない).
- 確かさ: 画像と説明書から推測した(送られるところは画像にない)

## 2. 長い質問のウィンドウを一度使うと, 次にホットキーを押してもChatGPTのウィンドウが出る

- 画像: `45_T40_打ってから.png`, `46_T41_隠して出し直した.png`, `47_T42_modeの印にマウスを乗せた.png`, `48_T43_modeの印を押した.png`
- 起きること: `Shift+Enter`か`c `で長い質問のウィンドウにして何か打ち, 隠してから出し直すと, 検索の入力欄ではなく, 書きかけを全部選んだ形のChatGPTのウィンドウが出る(T41). 下の帯は`Type to start over → Continue`だけで, 検索に戻る方法は書いていない. 上の帯の`Esc Close`を押しても, 次に出すとまたこのウィンドウになる(READMEの「書くウィンドウは`Esc`まで閉じず, 次に出すと書きかけを全部選んだ形で出す」). T42とT43はモードの印を撮る場面のはずが, このウィンドウのまま撮れていて, 検索に戻れていない.
- 困ること: ファイルを開こうとしてホットキーを押した人は, `kaigi`と打てば探せると思って打つ. 実際は書きかけが`kaigi`に置き換わり, `Enter`でChatGPTに`kaigi`が送られる(1件目と同じく社外に送る). `Close`と書いてあるのに閉じた扱いにならないので, 「アプリがChatGPT専用に変わった」と受け取り, 戻し方が分からないまま使うのをやめる.
- 重さ: 高
- 直し方の案:
  - 下の帯を`Type to start over · → Continue · Backspace Back to search`にし, 検索に戻るキーを見せる.
  - 上の帯の`Esc Close`を`Esc Hide (draft kept)`に変え, 「閉じる」ではなく「書きかけを残して隠す」ことを文字で示す.
- 確かさ: 画像で見て分かった(戻るキーが`Backspace`であることは仕様から推測)

## 3. `Empty Recycle Bin`が`Enter`1回で, 確認なしにごみ箱を空にする

- 画像: `28_T25__の一覧(PageDown_2).png`
- 起きること: `?`の一覧を`↓`で下りていくと`Empty Recycle Bin / Delete everything in the Recycle Bin`の行がある. すぐ下の`Restart`, `Shut down`, `Sign out`には`Press Enter twice`とあるが, この行にはない. 仕様では`Enter`1回で実行し, Windowsの「ごみ箱を空にしますか」の確認も出さない.
- 困ること: `?`の一覧は「何ができるか」を眺めるために開くので, `↓`と`Enter`で順に試す. ほかの行は2回押しが要ると覚えた人ほど, この行も1回では何も起きないと思って押す. ふつうの検索で`recycle`や`gomibako`と打ってごみ箱を開こうとしたときにも, この行が上に出れば同じことが起きる. 消したファイルを取り戻す手段がなくなる.
- 重さ: 高
- 直し方の案:
  - `Restart`などと同じく`Enter`2回にし, 2行目を`Press Enter twice`にする.
  - 1回目で行を`Press Enter again to delete 12 items`のように, 消える件数を出す.
- 確かさ: 画像と説明書から推測した(1回で実行することは仕様とコードの`SHERB_NOCONFIRMATION`で確認. ふつうの検索で上に出るかは未確認)

## 4. `k `の一覧で選んで`Enter`すると, 確認なしに同じ名前のソフトを全部終わらせる

- 画像: `33_T28_kill(空).png`, `X3_kill_メモ帳が2つあるとき.png`, `71_D11_kill(ダーク).png`
- 起きること: `k `の一覧には`dockerd.exe`, `Hyper-V Host Compute Service`, `Message Queuing Service`など, 窓のない裏方のソフトも並び, どの行の右端にも赤い`kill`が付く. メモ帳を2つ開いているときは`notepad.exe ×2 · kill-alpha.txt - Notepad, kill-beta.txt - Notepad`の1行にまとまり, `Enter`で2つとも確認なしに終わる.
- 困ること: `kill`という語は, ふだんの仕事では「殺す」としか読めず, 何が起きるか(保存していない内容が消える, 裏方のソフトが止まる)が伝わらない. メモ帳の片方だけを閉じたくて選ぶと, もう片方の書きかけも消える. `No window`の行が何のソフトか分からないまま止めると, 会社のPCの管理用のソフトやサービスが止まる.
- 重さ: 高
- 直し方の案:
  - 右端を`kill`から`end`か`force quit`にし, 2行目の先頭に`Unsaved work is lost`を足す. 2つ以上まとまった行と`No window`の行は, `Enter`2回で終わらせる.
  - 何も打っていないときは窓のあるソフトだけを出し, 窓のないものは`Show background processes`の行を選んだときだけ出す.
- 確かさ: 画像と説明書から推測した(確認なしに全部終わることはREADMEと仕様で確認)

## 5. 何も打っていない画面から, 何ができるか, 次に何をするかが分からない

- 画像: `03_T03_自動起動に答えたあと.png`, `06_T04_ホットキーで出した(空).png`, `61_D01_空(ダーク).png`
- 起きること: 初めての設定が済むと, 入力欄と`Search apps, files, bookmarks, or paste a path`の薄い字, 左の点線の`mode`の印だけが出る. 下の帯の`Hotkey set: Ctrl+F12`は次に出したとき消え(T04), 一覧も案内もない(`Show recent items`は初めオフ). `?`で一覧が出ること, `Esc`で隠れること, 隠れたあとトレイに残ることは画面のどこにも書いていない.
- 困ること: スタートメニューのように一覧から選ぶつもりで開いた人は, 白い帯だけを見て「何を打てばよいか」で止まる. `?`の一覧(`26_T24__の一覧.png`)はよくできているのに, そこへ行く道がREADMEにしかない. `Esc`で消えたあとは, タスクバーにもアイコンが見えない(トレイの`^`の中に隠れている)ので, ホットキーを忘れると出し方が分からず, 終了したと思ってexeをもう一度起動する.
- 重さ: 中
- 直し方の案:
  - 何も打っていないときは一番下の行に`Type part of a name · ? for all features · Esc to hide`を出す. 初めの数回だけでもよい.
  - 初めての設定の最後の帯を`Ready. Press Ctrl+F12 anytime to open. Hikidashi stays in the tray (^).`にし, 出し方と居場所を一度に伝える.
- 確かさ: 画像で見て分かった(トレイのアイコンが`^`の中にあることは推測)

## 6. ふつうの語の頭に1文字と空白を打つと, 気づかないうちにモードが変わる

- 画像: `42_T37_アプリ(空).png`, `39_T34_WSL(なし).png`, `40_T35_Box(なし).png`, `55_T48_設定の区分3.png`
- 起きること: `a `, `f `, `b `, `k `, `w `, `g `, `c `は, 先頭に打つと種類を絞るモードになり, 入力欄の左の印が`app`, `wsl`などに変わる. たとえば`見積書_A社`を探そうと`a mitsumori`と打つと, アプリだけを探すので見積のファイルは出ない. `c `なら長い質問のウィンドウに切り替わる. WSLやBox Driveのない人が`w `や`bx `に入っても, 入力欄に`Search your WSL home`が出るだけで, 何を打っても何も出ない(Outlookのときは`Outlook is not available`と出るのに).
- 困ること: 左の印は小さく, 灰色なので, 変わったことに気づかない. 「`a`を打つと見積が出ない」と検索が壊れたと受け取る. 戻すのが`Backspace`であることも画面にない.
- 重さ: 中
- 直し方の案:
  - モードに入った直後の一番下の行に`Apps only · Backspace to search everything`を出す.
  - WSLやBox Driveが見つからないPCでは, `Outlook`と同じく`WSL is not installed`, `Box Drive is not installed`の行を出す.
- 確かさ: 画像と説明書から推測した(`a mitsumori`の結果は画像にない)

## 7. モードの印の名前が, `?`の一覧や設定画面の名前と違う

- 画像: `33_T28_kill(空).png`, `35_T30_保存した結果(空).png`, `31_T26_計算(空).png`, `34_T29_クリップボードの履歴.png`, `27_T25__の一覧(PageDown_1).png`, `55_T48_設定の区分3.png`
- 起きること: 同じ機能が場所によって別の名前で出る. `?`の一覧と設定画面では`End a process`, `Saved results`, `Calculator`, `Clipboard history`, `Box`. 入力欄の左の印では`kill`, `snap`, `calc`, `clipboard`, `box`. 打つキーワードは`k`, `snap`, `=`, `cb`, `bx`.
- 困ること: 1つの機能に3つの名前があるので, 「`End a process`を選んだのに`kill`という別のものに入った」と感じる. `snap`は「写真を撮る」と読めるので, 保存した計算の結果とは結び付かない. 何度か使っても名前と中身が頭の中で一致しない.
- 重さ: 中
- 直し方の案:
  - 左の印を`?`の一覧の名前の短い形にそろえる(`End process`, `Saved`, `Calculator`, `Clipboard`).
  - `?`の一覧の右端のキーワード(`k ␣`)と同じ形を印にも小さく添え, 「この印 = このキーワード」が分かるようにする.
- 確かさ: 画像で見て分かった

## 8. `mode`の印が押せるものに見えず, `mode`という語も意味が伝わらない

- 画像: `06_T04_ホットキーで出した(空).png`, `49_T44_マウス前.png`, `74_D14_modeの印を押した(ダーク).png`
- 起きること: 入力欄の左に点線の枠と灰色の`mode`の字がある. 押すと, ウィンドウの左の外に丸いボタン(`All`, `Files and folders`, `Calculator`, `ChatGPT`, `Calendar`, `More`)が縦に並ぶ.
- 困ること: 点線で灰色なので「入力の例」か「使えない部品」に見え, 押せると気づかない. `mode`は何のモードか分からない. 気づけば, 押すだけで種類を選べ, `More`で`?`の一覧にも行けるので, 初めての人にとって一番の入口になるはずの部品が目立っていない.
- 重さ: 中
- 直し方の案:
  - 何も選んでいないときの印を`All ▾`にし, 押すと選べる部品の形にする.
  - マウスを乗せたときに`Choose what to search`のツールチップを出す.
- 確かさ: 画像で見て分かった(ツールチップがないかは`T42`が書く窓のまま撮れていて確かめられない)

## 9. 設定ファイルの書き間違いの知らせが, どのファイルか, 何が起きているかを伝えない

- 画像: `52_T47_設定の書き間違い.png`
- 起きること: 一覧の下に赤い字で`config.toml line 6: key with no value, expected `=``と出る. 検索はふつうに動く. 仕様では, 書き間違いがある間は設定が全部初期値に戻って動く.
- 困ること: `config.toml`がどこにあるか, `key`や`=`が何かが分からない. 検索は動いているので無視するが, その間ホットキーやキーワード, 探すフォルダーが初めの値に戻っていて, 「設定したのに効かない」と別の不具合だと思う.
- 重さ: 中
- 直し方の案:
  - `Settings file has an error on line 6. Your settings are not applied until it is fixed. → Open settings`とし, `→`か`Enter`で設定画面か`config.toml`を開けるようにする.
- 確かさ: 画像と説明書から推測した(初期値で動くことは仕様で確認)

## 10. ダークのテーマで, 選ばれている行より, 選ばれていない行の方が目立つ

- 画像: `62_D02_kaigi(ダーク).png`, `65_D05_ブックマーク(ダーク).png`, `67_D07_xlsx(ダーク).png`, `X5_同じ名前のパス_ダーク.png`
- 起きること: ダークでは, 選ばれている1行目は地がわずかに明るいだけで, 一致した字は白い. 2行目以下は一致した字がクレイ色になる. `dashboard`では2行目の`Dashboard`全体がクレイ色で, 1行目は白い.
- 困ること: 色の付いた行が「選ばれている行」に見えるので, `Enter`で2行目が開くと思い込む. 実際は1行目が開くので, 違うファイルやページを開く.
- 重さ: 中
- 直し方の案:
  - 選ばれている行の地をもう一段明るくするか, 左端に細いクレイ色の棒を付けて, 選ばれていることを形で示す.
  - クレイ色の一致の字を選ばれている行にだけ使い, ほかの行は太字だけにする(ライトと同じ扱い).
- 確かさ: 画像で見て分かった

## 11. 同じ名前の行が並ぶと, どちらを選べばよいか分からない(アプリ, ブックマーク)

- 画像: `13_T11_同じ名前のアプリ(notepad).png`, `14_T12_同じ題名のブックマーク(dashboard).png`
- 起きること: `notepad`では`Notepad / Tools`と`Notepad (Tools) / notepad · App`の2行が出る. `dashboard`では`Dashboard / Chrome · Bookmarks bar`が2行, まったく同じ見た目で出る.
- 困ること: ファイルは違うフォルダー名を太字にして区別できるようになっているのに, アプリとブックマークは見分ける手がかりがない. ブックマークは開いてみるまで, どちらが目的のページか分からない.
- 重さ: 中
- 直し方の案:
  - 同じ題名のブックマークは2行目にURLのホスト名を足す(`Chrome · Bookmarks bar · grafana.example.com`).
  - 同じ名前のアプリは, 2行目に置き場所の違い(`Start menu`と`Tools folder`など)を出すか, 同じexeなら1行にまとめる.
- 確かさ: 画像で見て分かった

## 12. 名前と関係の薄いシステムのファイルが一覧に混ざる

- 画像: `10_T08_同じ名前(readme).png`, `11_T09_同じ名前で深いパス(spec).png`
- 起きること: `readme`と打つと, `README.md`の下に`NTUSER.DAT{1786e709-dec0-...}.TMContainer0000...`が2行出る. `spec`では`System.Private.Windows.Core.dll`が3行出る. どちらも飛び飛びの字が一致しただけ.
- 困ること: 見慣れない英数字のファイルが出ると, 「ウイルスか」「何か壊したか」と不安になる. 開いたり`→`で`Copy file`したりして触ると, Windowsの大事なファイルを動かしかねない.
- 重さ: 中
- 直し方の案:
  - `NTUSER.DAT*`, `AppData`, `.dotnet`など, ユーザーのフォルダーの中のシステム用のファイルとフォルダーを, 初めから`Excluded folders`に入れておく.
  - 飛び飛びの一致は, 続けて一致したものが3件以上あるときは出さない.
- 確かさ: 画像で見て分かった

## 13. `→`の操作のメニューの語が, 何が起きるかを伝えない

- 画像: `23_T21_→の操作のメニュー.png`, `68_D08_→のメニュー(ダーク).png`, `58_T48_設定の区分6.png`
- 起きること: ファイルで`→`を押すと, 一番上に`Copy file`が選ばれた形で出て, 下に`Open with...`, `Open folder`, `Copy path`, `Copy WSL path`, 一番下に`Enter Run ← Back`と出る. 設定画面には`Open in another app`と`Open with... (list of apps)`が別の項目として並ぶ.
- 困ること: `Copy file`は「ファイルを複製する」とも読め, 押すと同じフォルダーにコピーができると思って試せない. `Run`は「プログラムを動かす」の語なので, コピーやフォルダーを開く操作の案内として合わない. `Copy WSL path`は何か分からない. `Open in another app`と`Open with...`の違いも分からない.
- 重さ: 低
- 直し方の案:
  - `Copy file`を`Copy file (to paste in Explorer or mail)`にし, 一番上は`Open folder`にする(初めての人が一番使う操作のため).
  - 下の帯を`Enter Do it  ← Back`か`Enter Select  ← Back`にする. `Copy WSL path`はWSLのある人にだけ出す.
- 確かさ: 画像で見て分かった

## 14. 設定画面に, 開発者向けの語と数値がそのまま出る

- 画像: `53_T48_設定の区分1.png`, `54_T48_設定の区分2.png`, `57_T48_設定の区分5.png`, `59_T48_設定の区分7.png`, `60_T48_設定の区分8.png`
- 起きること: どの区分の下にも`Open config file`と`Copy setup prompt`がある. `Hotkeys`には`Enter combinations`, `Open with selected text / Types it in for you`. `Apps`には`.exe files here are listed as apps`, `WezTerm`, `Terminal to use`. `Web`には`Wait before Enter / Milliseconds, used when the Send button is not found`と`5000`, `3000`. 区分の名前に`Aliases`.
- 困ること: `Copy setup prompt`は押すと何がコピーされるのか, どこに貼るのか分からない. `Open config file`を押すとメモ帳で文字の設定が開き, 触ると9件目の書き間違いになる. `Milliseconds`の数値は変えてよいのか分からず, 不安なので設定画面自体を閉じる. `Aliases`は「別名」と知らないと, 自分で`mitsumori`に見積を割り当てる便利な機能に行き着かない. `Ctrl+Alt+Space`が初めから2つ目のホットキーとして登録されていることも, ここを開くまで分からない.
- 重さ: 低
- 直し方の案:
  - `Copy setup prompt`を`Copy text to ask an AI to change settings`にする. `Open config file`は区分の下ではなく`General`の一番下の`Advanced`にまとめる.
  - `Wait before Enter`などのミリ秒の項目は`Web`の下の`Advanced`に畳む. `Aliases`の説明の行を`Short words that open an app, page, file or folder. Example: type mitsumori to open 見積.xlsx`にする.
- 確かさ: 画像で見て分かった

## 15. `?`の一覧と計算の案内に, 高周波の計算の例が多く混ざる

- 画像: `28_T25__の一覧(PageDown_2).png`, `30_T25__の一覧(PageDown_4).png`, `31_T26_計算(空).png`
- 起きること: `?`の一覧の`Calculator`の行の説明は`Numbers, formulas, RF`, その下に`MIPI RFFE / mipi`の行がある. さらに下に`vswr 1.5`, `gamma 0.2+j0.4`, `50+j50@2G`, `100||7.958nH@2G`など8行以上の計算の例が続く. `= `の薄い字は`Calculate: 0x1F, 10dBm, (12+3)*4, mipi`で, 4つの例のうち3つが技術者向け.
- 困ること: 「何ができるか」を知りたくて`?`を開いた人にとって, 半分近くが意味の分からない行になり, 自分向けのソフトではないと感じる. `MIPI RFFE`の説明が`mipi`だけなので何の行かも分からない. 計算のモードに入っても, 消費税の計算のようなふつうの使い方の例がない.
- 重さ: 低
- 直し方の案:
  - `= `の薄い字を`Calculate: 1200*1.1, (12+3)*4, 0x1F`にし, ふつうの計算を先に置く.
  - `?`の一覧では計算の例を`Calculator examples`の1行にまとめ, `Enter`か`? calc`で例を広げる.
- 確かさ: 画像で見て分かった

## 16. ホットキーを押したあと, 決まったかどうかが自動起動の質問のあとまで分からない

- 画像: `01_T01_初めての起動(ホットキーを聞く).png`, `02_T02_ホットキーを押した(自動起動を聞く).png`, `03_T03_自動起動に答えたあと.png`
- 起きること: 初めの画面は`Press a hotkey...`と`Press the hotkey you want to use, for example Alt+Space`. キーを押すと, 入力欄の薄い字は`Search apps, ...`に変わるが, 下の帯は`Press the hotkey you want to use...`のままで, 自動起動を聞くダイアログが重なる. どのキーに決まったか(`Hotkey set: Ctrl+F12`)は, ダイアログに答えたあとに初めて出る.
- 困ること: 「ホットキー」という語を知らない人は, 何を押せばよいか(1つのキーか, 組み合わせか, 文字でもよいか)で迷う. 押したあと下の帯が変わらないので, 押せていないと思い, ダイアログの後ろでもう一度押す. ダイアログの`You can change this later from the tray icon`の「トレイのアイコン」がどれかも分からない.
- 重さ: 低
- 直し方の案:
  - 初めの帯を`Press a key combination to open Hikidashi, for example Alt+Space or Ctrl+F12`にし, 押した直後に帯を`Hotkey set: Ctrl+F12`に変えてからダイアログを出す.
  - ダイアログの2行目を`You can change this later from the Hikidashi icon near the clock (click ^ if hidden).`にする.
- 確かさ: 画像で見て分かった

## 決定済みの方針への意見

### ランチャーの画面が全部英語であること

- 画像: `16_T14_見つからない.png`, `33_T28_kill(空).png`, `43_T38_長い質問(空).png`
- 意見: 上の1, 2, 4, 7, 8件は, 語が日本語なら重さが下がる. `No results · Ctrl+Alt+Enter for Google`, `kill`, `Esc Close`, `mode`は, 英語が苦手な会社員には意味を推測する手がかりが少ない. 設定画面とトレイだけでなく, ランチャーの一番下の行と2行目の案内(`No results`, `Not found`, `Type to start over`)だけでも日本語に切り替えられると, 初めの数日でつまずく所が減る. 右端の種類(`app`, `file`)や名前は英語のままでも困らない.

## 良かった点

- `kaigi`, `mitsumori`, `shinchoku`と打つだけで, 日本語のファイルやフォルダーが変換なしに出る(`08_T06`, `09_T07`, `12_T10`).
- 引用符付きのパスやフォルダーのパスを貼ると, そのまま1行になり, ないパスには`Not found`と出る(`18_T16`, `19_T17`, `20_T18`).
- `?`の一覧で, 機能ごとに名前, 説明, 打つキーワードが並び, 再起動とシャットダウンは`Press Enter twice`で守られている(`26_T24`, `29_T25`).
