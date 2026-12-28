//! 設定画面, 知らせ, トレイのメニューの日本語(K24のQ5). ランチャーの画面は英語のまま(K1).
//! 英語の文をそのまま鍵にして日本語を引く. 表にない文は英語のまま出す.
//! `{}`を含む鍵は形で合わせ, 日本語の`{0}`, `{1}`に中身を入れる(中身も表にあれば日本語にする).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

static JA: AtomicBool = AtomicBool::new(false);

/// 設定の`[ui] language`(`auto`, `ja`, `en`)から言語を決める. `auto`はWindowsの表示言語
pub fn set_language(code: &str) {
    let ja = match code {
        "ja" => true,
        "en" => false,
        _ => (unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() } & 0x3ff) == 0x11,
    };
    JA.store(ja, Ordering::Relaxed);
}

pub fn is_ja() -> bool {
    JA.load(Ordering::Relaxed)
}

/// 今の言語の文にする
pub fn tr(s: &str) -> String {
    if !is_ja() || s.is_empty() {
        return s.to_string();
    }
    let (exact, patterns) = table();
    if let Some(j) = exact.get(s) {
        return j.to_string();
    }
    for (en, ja) in patterns {
        if let Some(caps) = capture(en, s) {
            let mut out = ja.to_string();
            for (i, c) in caps.iter().enumerate() {
                out = out.replace(&format!("{{{i}}}"), &tr(c));
            }
            return out;
        }
    }
    s.to_string()
}

/// `{}`を含む形`en`に`s`が合えば, `{}`の中身を返す
fn capture(en: &str, s: &str) -> Option<Vec<String>> {
    let parts: Vec<&str> = en.split("{}").collect();
    let mut rest = s.strip_prefix(parts[0])?;
    let mut caps = vec![];
    for (i, p) in parts.iter().enumerate().skip(1) {
        if i == parts.len() - 1 {
            let c = rest.strip_suffix(p)?;
            if c.is_empty() {
                return None;
            }
            caps.push(c.to_string());
        } else {
            let at = rest.find(p).filter(|&a| a > 0)?;
            caps.push(rest[..at].to_string());
            rest = &rest[at + p.len()..];
        }
    }
    Some(caps)
}

type Table = (HashMap<&'static str, &'static str>, Vec<(&'static str, &'static str)>);

fn table() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| {
        let mut exact = HashMap::new();
        let mut patterns = vec![];
        for &(en, ja) in PAIRS {
            if en.contains("{}") {
                patterns.push((en, ja));
            } else {
                exact.insert(en, ja);
            }
        }
        // `{}`の外の字が長い形から先に合わせる. 短い形(`{} files`)が先に合うと, 長い形の文
        // (`Allowed {}: reads files`)が途中で切られて崩れるため(2026-12-28). 同じ長さは表の順のまま
        patterns.sort_by_key(|(en, _)| std::cmp::Reverse(en.replace("{}", "").chars().count()));
        (exact, patterns)
    })
}

#[cfg(test)]
mod tests {
    use super::table;

    #[test]
    fn file_permission_lines_are_not_split_by_the_short_files_pattern() {
        super::JA.store(true, super::Ordering::Relaxed);
        for (en, ja) in [
            ("Allowed 12/28: reads files", "12/28に許可: ファイルを読む"),
            ("Allowed 12/28: reads the clipboard and reads files", "12/28に許可: クリップボードとファイルを読む"),
            ("Allowed 12/28: sends what you type to api.example.com and reads files", "12/28に許可: 打った文字をapi.example.comに送り, ファイルを読む"),
            ("Allowed 12/28: sends what you type to api.example.com, reads the clipboard and reads files", "12/28に許可: 打った文字をapi.example.comに送り, クリップボードとファイルを読む"),
            ("Allowed Parts: reads Parts table", "Partsに許可: Parts tableを読む"),
            ("3 files", "3ファイル"),
        ] {
            assert_eq!(super::tr(en), ja, "{en}");
        }
    }

    #[test]
    fn search_folder_settings_have_japanese_labels_and_hints() {
        let (exact, _) = table();
        for (en, ja) in [
            ("Files and folders to search", "探すファイルとフォルダー"),
            ("Names of files and folders here are searched.", "ここにあるファイルとフォルダーの名前を探します."),
            ("Folders with apps", "アプリのあるフォルダー"),
            (".exe files and shortcuts here are shown as apps, in addition to the Start menu.", "ここにある.exeとショートカットを, スタートメニューのアプリと一緒にアプリとして出します."),
        ] {
            assert_eq!(exact.get(en), Some(&ja), "{en}");
        }
    }
}

const PAIRS: &[(&str, &str)] = &[
    ("Reads files in {}: you choose the folder next", "{0}内のファイルを読みます. 次にフォルダーを選びます"),
    ("Reads {}: you choose the file next", "{0}を読みます. 次にファイルを選びます"),
    ("Reads files in {}: ", "{0}内のファイルを読みます: "),
    ("Reads {}: ", "{0}を読みます: "),
    ("Can't send what you type, read other files or the clipboard, or run programs.", "入力した内容の送信, ほかのファイルやクリップボードの読み取り, プログラムの実行はできません."),
    ("Can't send what you type, read other files, or run programs.", "入力した内容の送信, ほかのファイルの読み取り, プログラムの実行はできません."),
    ("Can't send what you type or read other files or the clipboard.", "入力した内容の送信や, ほかのファイルやクリップボードの読み取りはできません."),
    ("Can't send what you type or read other files.", "入力した内容の送信や, ほかのファイルの読み取りはできません."),
    ("Can't read other files or the clipboard, or run programs.", "ほかのファイルやクリップボードの読み取り, プログラムの実行はできません."),
    ("Can't read other files or run programs.", "ほかのファイルの読み取りや, プログラムの実行はできません."),
    ("Can't read other files or the clipboard.", "ほかのファイルやクリップボードは読み取れません."),
    ("Can't read other files.", "ほかのファイルは読み取れません."),
    ("Reads the windows that are open (app, title, position), and opens and moves them", "開いているウィンドウのアプリ, タイトル, 位置を読み, ウィンドウを開いて移動します"),
    ("Arranging {}/{}…", "ウィンドウを配置中 {0}/{1}…"),
    ("Restored {} · opened {} · moved {} · could not place {}", "{0}を復元しました · 開いた窓 {1}件 · 移動した窓 {2}件 · 配置できなかったアプリ {3}"),
    ("Restored {} · opened {} · moved {}", "{0}を復元しました · 開いた窓 {1}件 · 移動した窓 {2}件"),
    ("Could not start arranging windows: {}", "ウィンドウの配置を始められませんでした: {0}"),
    ("Could not finish arranging windows", "ウィンドウの配置を完了できませんでした"),
    ("Workspaces", "ワークスペース"),
    ("workspace", "ワークスペース"),
    ("{} windows · {} displays · saved {}", "窓{0}個 · 画面{1}台 · 保存日 {2}"),
    ("{} windows · 1 display · saved {}", "窓{0}個 · 画面1台 · 保存日 {1}"),
    ("Save current layout…", "今の配置を保存…"),
    ("Type a name after ws to save the windows that are open now", "wsの後に名前を入力すると, 開いている窓の配置を保存できます"),
    ("Save current layout as “{}”", "今の配置を「{0}」として保存"),
    ("Replace “{}”", "「{0}」を上書き"),
    ("{} windows on {} displays: {}", "画面{1}台に窓{0}個: {2}"),
    ("{} windows on 1 display: {}", "画面1台に窓{0}個: {1}"),
    ("{} windows on {} displays", "画面{1}台に窓{0}個"),
    ("{} windows on 1 display", "画面1台に窓{0}個"),
    ("Saved {} · {} windows", "「{0}」を保存しました · 窓{1}個"),
    ("Opens the apps and puts each window back. Files, folders and pages are not reopened.", "アプリを開き, 保存した位置と大きさに窓を戻します. ファイル, フォルダー, ページは開き直しません."),
    ("Restore workspace", "ワークスペースを復元"),
    ("Delete workspace", "ワークスペースを削除"),
    ("Press Enter again to delete", "もう一度Enterを押すと削除します"),
    ("Deleted {}", "「{0}」を削除しました"),
    ("This workspace is no longer saved", "このワークスペースは削除されています"),
    ("Could not identify a display", "画面を特定できませんでした"),
    ("Could not save extension data: {}", "拡張のデータを保存できませんでした: {0}"),
    ("Could not read extension data: {}", "拡張のデータを読み取れませんでした: {0}"),
    ("Extension data exceeds 1 MiB.", "拡張のデータが1MiBを超えています."),
    ("{} · Finished in {}", "{0} · {1}で完了"),
    ("{} · Failed (exit {}) after {}", "{0} · {2}で失敗(終了コード{1})"),
    // 区分と見出し
    ("General", "全般"),
    ("Keywords", "キーワード"),
    ("Search", "検索"),
    ("Apps", "アプリ"),
    ("Actions", "操作メニュー"),
    ("Aliases", "エイリアス"),
    ("Files", "ファイル"),
    ("Folders", "フォルダー"),
    ("Bookmarks", "ブックマーク"),
    ("End a process", "プロセスを終了"),
    ("Clipboard history", "クリップボードの履歴"),
    ("Calculator", "計算"),
    ("Saved calculations", "保存した計算"),
    ("Saved: {}", "保存済み: {0}"),
    ("Could not save results: {}", "結果を保存できませんでした: {0}"),
    ("Calendar", "予定"),
    ("Dictionary", "辞書"),
    ("Look up words in your dictionary files", "辞書ファイルの語を調べる"),
    ("Nothing here yet", "まだありません"),
    // 全般
    ("Startup", "起動"),
    ("Start when Windows starts", "Windowsの起動時に開始"),
    ("Display", "表示"),
    ("Language", "言語 (Language)"),
    ("Theme", "テーマ"),
    ("Same as Windows", "Windowsに合わせる"),
    ("Light", "ライト"),
    ("Dark", "ダーク"),
    // キー
    ("Hotkeys", "ホットキー"),
    ("no hotkey", "ホットキーなし"),
    ("Show the window", "窓を出す"),
    ("Open Hikidashi", "Hikidashiを開く"),
    ("Works in any app", "どのアプリからでも開きます"),
    ("Open with selected text", "選択した文字で開く"),
    ("Types it in for you", "選択中の文字を入れて開きます"),
    ("Not set", "未設定"),
    ("Change", "変更"),
    ("Clear", "解除"),
    ("Selection hotkey must look like \"Ctrl+Alt+Space\" (with Ctrl, Alt, Shift or Win).", "「選択した文字で開く」のホットキーは「Ctrl+Alt+Space」のように書いてください(Ctrl, Alt, Shift, Winのどれかと一緒に)."),
    ("Enter combinations", "Enterの組み合わせ"),
    ("Not used", "使わない"),
    ("Ask ChatGPT", "ChatGPTに聞く"),
    ("Search Google", "Googleで検索"),
    ("Long question", "長い質問を書く"),
    ("Run as admin", "管理者として実行"),
    ("Open in terminal", "ターミナルで開く"),
    // キーワード
    ("Type a keyword and a space to search only that kind. Leave it empty to turn it off.", "キーワードと空白に続けて打つと, その種類だけを検索します. 空にすると使いません."),
    ("Mode buttons", "モードのボタン"),
    ("Shown from the top when you click the mode label. Up to 5.", "入力欄の左の印をクリックすると, 上から順に並びます. 5個まで."),
    ("Add a mode", "モードを足す"),
    ("No keyword", "キーワードなし"),
    ("Files and folders", "ファイルとフォルダー"),
    // 検索
    ("Show recent items", "最近使ったものを表示"),
    ("When the box is empty", "入力欄が空のときに出します"),
    ("Keeps copied text and files in memory only", "コピーした文字とファイルを, メモリの中だけに残します"),
    ("Files and folders to search", "探すファイルとフォルダー"),
    ("Names of files and folders here are searched.", "ここにあるファイルとフォルダーの名前を探します."),
    ("Folders with apps", "アプリのあるフォルダー"),
    (".exe files and shortcuts here are shown as apps, in addition to the Start menu.", "ここにある.exeとショートカットを, スタートメニューのアプリと一緒にアプリとして出します."),
    ("Box and your WSL home are found automatically, and searched with their keywords.", "BoxとWSLのホームは自動で見つけ, キーワードを打ったときだけ検索します."),
    ("Excluded folders", "除外するフォルダー"),
    ("Everything inside them is excluded too.", "中のフォルダーとファイルも除外します."),
    ("Excluded names", "除外する名前"),
    ("Names to exclude anywhere, also in WSL. * matches anything.", "どこにあっても, この名前のものを除外します. WSLにも効き, *も使えます."),
    ("Add", "追加"),
    ("Remove", "削除"),
    ("Edit", "編集"),
    ("Restore defaults", "初期値に戻す"),
    ("Browse…", "参照"),
    // アプリ
    ("Open in another app", "別のアプリで開く"),
    ("Shown as \"Open in …\" in the actions menu. Apps that are not installed are not shown.", "操作メニューの「Open in …」に出ます. 入っていないアプリは出ません."),
    ("Name", "名前"),
    ("App", "アプリ"),
    ("Terminal", "ターミナル"),
    ("Terminal to use", "使うターミナル"),
    ("For \"Open in terminal\"", "「ターミナルで開く」で使います"),
    ("Automatic", "自動"),
    ("  · not installed", "  · 入っていない"),
    ("(find automatically)", "(自動)"),
    ("Open with Enter", "Enterで開く"),
    ("Files with these extensions open in another app when you press Enter.", "これらの拡張子のファイルは, Enterで指定のアプリが開きます."),
    ("Extension", "拡張子"),
    ("Folders open in", "フォルダーを開くアプリ"),
    ("Add extension", "拡張子を追加"),
    ("Edit extension", "拡張子を編集"),
    ("Type one extension, for example txt.", "txtのように拡張子を1つ入力してください."),
    ("Choose an app from the list.", "一覧からアプリを選んでください."),
    ("There is already an app for .{}.", ".{0}にはすでにアプリが設定されています."),
    ("Your actions", "追加した操作"),
    ("Shown after the built-in actions on rows of that kind.", "対象の行の操作メニューで, 本体の操作の後に表示します."),
    ("Shown on", "対象"),
    ("Runs", "実行するもの"),
    ("Create with AI…", "AIで作る…"),
    ("Add URL action…", "URLの操作を追加…"),
    ("Open scripts folder", "スクリプトの場所を開く"),
    ("Built-in actions", "同梱の操作"),
    ("Open WSL here", "ここでWSLを開く"),
    ("URLs", "URL"),
    ("Text", "文字"),
    ("Add URL action", "URLの操作を追加"),
    ("Edit URL action", "URLの操作を編集"),
    ("Placeholders: {}", "差し込み欄: {0}"),
    ("Action URL must start with http:// or https://", "URLはhttp://またはhttps://で始めてください."),
    ("Unmatched brace in action URL", "URLの { と } が対応していません."),
    ("Unknown placeholder \"{}\" in {} action URL", "{1}向けのURLには差し込み欄「{0}」を使えません."),
    ("The action is no longer in the list.", "一覧にこの操作が見つかりません."),
    ("Could not open the scripts folder: {}", "スクリプトのフォルダーを開けませんでした: {0}"),
    ("Create with AI", "AIで作る"),
    ("For", "対象"),
    ("Extensions", "拡張子"),
    ("For example: s2p, csv", "例 s2p, csv"),
    ("What should it do?", "何をする操作ですか?"),
    ("Describe what the action should do.", "操作の内容を入力してください."),
    ("Type extensions separated by commas, for example s2p, csv.", "s2p, csvのように, 拡張子をコンマで区切って入力してください."),
    ("Could not ask ChatGPT.", "ChatGPTに質問を渡せませんでした."),
    ("Save as an action? · {}", "操作として保存しますか? · {0}"),
    ("{} · Shown on {}", "{0} · 対象は{1}"),
    ("Saved · {}", "保存しました · {0}"),
    ("{}. Press → on {} to use it.", "{0}に保存しました. {1}の行で→を押すと使えます."),
    ("files", "ファイル"),
    ("folders", "フォルダー"),
    ("apps", "アプリ"),
    ("text", "文字"),
    ("a file", "ファイル"),
    ("a folder", "フォルダー"),
    ("an app", "アプリ"),
    ("a URL", "URL"),
    ("a text row", "文字"),
    // 操作メニュー
    ("Choose what appears when you press the right arrow key on a row.", "行を選んで→を押したときに出すものを選びます."),
    ("Apps in the Start menu", "スタートメニューのアプリ"),
    ("File and folder names", "ファイルとフォルダーの名前"),
    ("Chrome and Edge bookmarks", "ChromeとEdgeのブックマーク"),
    ("Running apps", "動いているアプリ"),
    ("Files in your WSL home", "WSLのホームのファイル"),
    ("Files in Box Drive", "Box Driveのファイル"),
    ("Search on Google", "Googleで検索"),
    ("A long question to ChatGPT", "ChatGPTへの長い質問"),
    ("Text and files you copied", "コピーした文字とファイル"),
    ("Numbers, formulas, RF, MIPI", "進数, 式, RF, MIPI"),
    ("Calculation results saved with Ctrl+S", "Ctrl+Sで保存した計算の結果"),
    ("Save the calculation result (see snap)", "計算の結果を保存(snapで見る)"),
    ("Outlook appointments", "Outlookの予定"),
    ("Copy file", "ファイルをコピー"),
    ("Open new window", "新しく起動"),
    ("Open the folder it is in", "場所を開く"),
    ("Copy path", "パスをコピー"),
    ("Copy WSL path (only with WSL)", "WSLのパスをコピー"),
    ("Run as administrator", "管理者として実行"),
    ("Open in Explorer", "Explorerで開く"),
    ("Open with... (list of apps)", "プログラムから開く(アプリの一覧)"),
    ("Attach to new mail (Outlook)", "新しいメールに添付(Outlook)"),
    ("Open with…", "プログラムから開く…"),
    ("Choose another app…", "別のアプリを選ぶ…"),
    ("Attach to new mail", "新しいメールに添付"),
    ("No apps found for this file", "このファイルに関連付いたアプリがありません"),
    // Web
    ("Browser", "ブラウザー"),
    ("Bookmarks are read from both browsers, in these profiles.", "ブックマークは両方のブラウザーから, ここで選んだプロフィールのものを読みます."),
    ("Windows default", "Windowsの既定"),
    ("Open pages in", "ページの開き方"),
    ("New window", "新しいウィンドウ"),
    ("New tab", "新しいタブ"),
    ("Chrome profile", "Chromeのプロフィール"),
    ("Edge profile", "Edgeのプロフィール"),
    ("How to open ChatGPT", "ChatGPTの開き方"),
    ("Type the question into ChatGPT", "ChatGPTに入れて送る"),
    ("Send automatically", "自動で送る"),
    ("Only after checking the question is in the input box", "入力欄に入ったのを確かめてから"),
    ("Copy, then open", "コピーして開く"),
    ("Hide Markdown marks", "Markdownの記号を隠す"),
    ("In long questions, except on the line you edit", "長い質問で, 書いている行のほか"),
    ("When nothing matches", "一致がないとき"),
    ("Shown as rows when no result matches. The first one runs on Enter. Use {q} for what you typed.", "一致がないときに一覧に出ます. Enterを押すと先頭の行が開きます. {q}に打った文字が入ります."),
    ("Use {q} for what you typed.", "{q}に打った文字が入ります."),
    ("Type ChatGPT or Google to add it back.", "ChatGPTかGoogleと打つと同梱のものを戻せます."),
    ("Add…", "追加…"),
    ("Move up", "上へ"),
    ("Move down", "下へ"),
    ("Key", "キー"),
    ("None", "なし"),
    ("(built in)", "(同梱)"),
    ("Add fallback", "一致がないときの行を追加"),
    ("Edit fallback", "一致がないときの行を編集"),
    // エイリアスと, 小さな窓
    ("Short words that open an app, a web page, a command, a file or a folder.", "短い語で, アプリ, Webページ, コマンド, ファイル, フォルダーを開きます."),
    ("Word", "語"),
    ("Kind", "種類"),
    ("Opens", "開くもの"),
    ("All", "すべて"),
    ("Web pages", "Webページ"),
    ("Commands", "コマンド"),
    ("No group", "グループなし"),
    ("Group", "グループ"),
    ("Web page", "Webページ"),
    ("Command", "コマンド"),
    ("File", "ファイル"),
    ("Folder", "フォルダー"),
    ("Choose a file", "ファイルを選ぶ"),
    ("Choose a folder", "フォルダーを選ぶ"),
    ("Add alias", "エイリアスを追加"),
    ("Edit alias", "エイリアスを編集"),
    ("Add app", "アプリを追加"),
    ("Edit app", "アプリを編集"),
    ("What you type, for example ppt", "打つ文字です(例: ppt)"),
    ("Web address", "アドレス"),
    ("{q} is replaced with what you type after the word.", "{q}は, 語のあとに打った文字に置き換わります."),
    ("Use {q?} if it can be left empty.", "空でも開くなら{q?}と書きます."),
    ("Shown as \"Open in <name>\"", "「Open in <名前>」と出ます"),
    ("App (.exe)", "アプリ (.exe)"),
    ("Empty: VS Code, WezTerm and so on are found by name.", "空なら, VS CodeやWezTermなどは名前から探します."),
    ("What to pass", "渡し方"),
    ("The selected item", "選んだものを渡す"),
    ("Its folder", "フォルダーを渡す"),
    ("Custom", "自分で書く"),
    ("Arguments", "引数"),
    ("{path}: the selected item, {dir}: its folder", "{path}は選んだもの, {dir}はそのフォルダー"),
    ("Choose an app", "アプリを選ぶ"),
    // 下のボタンと確かめ
    ("Open config file", "設定ファイルを開く"),
    ("Copy setup prompt", "設定プロンプトをコピー"),
    ("Export…", "書き出す…"),
    ("Import…", "読み込む…"),
    ("Export settings", "設定を書き出す"),
    ("Import settings", "設定を読み込む"),
    ("These are saved:", "次の項目を書き出します."),
    ("Settings, aliases and keywords", "設定, エイリアス, キーワード"),
    ("Extensions and their settings", "拡張とその設定"),
    ("{} extensions · secrets are not included", "拡張{0}件 · 秘密は含めません"),
    ("Scripts", "スクリプト"),
    ("{} scripts", "{0}件"),
    ("Dictionaries", "辞書"),
    ("{} files", "{0}ファイル"),
    ("Workspaces", "ワークスペース"),
    ("{} workspaces", "{0}件"),
    ("Paths in your user folder are saved as %USERPROFILE%. Secrets such as API tokens are not saved; enter them again after importing.", "利用者フォルダー内のパスは%USERPROFILE%で保存します. APIトークンなどの秘密は, 読み込んだあとに入力し直してください."),
    ("ZIP files (*.zip)", "ZIPファイル (*.zip)"),
    ("Hikidashi settings (*.zip, *.toml, *.js, *.ps1, *.py, *.bat, *.cmd, *.csv, *.tsv)", "Hikidashiの設定 (*.zip, *.toml, *.js, *.ps1, *.py, *.bat, *.cmd, *.csv, *.tsv)"),
    ("From {} (exported {}).", "読み込み元は{0}です({1}に書き出しました)."),
    ("From {} (an extension).", "読み込み元は拡張の{0}です."),
    ("From {} (a dictionary).", "読み込み元は辞書の{0}です."),
    ("From {} (a script).", "読み込み元はスクリプトの{0}です."),
    ("From {}.", "読み込み元は{0}です."),
    ("Your current settings are replaced with the imported ones.", "現在の設定を, 読み込んだ設定で置き換えます."),
    ("A copy of the current settings is kept in {}.", "現在の設定の控えを{0}に残します."),
    ("{} need their secrets again.", "{0}の秘密は入力し直してください."),
    ("+1 extension: {}", "拡張を1件追加: {0}"),
    ("(keyword {})", "(キーワード {0})"),
    ("Your other settings stay as they are.", "このファイルだけを読み込みます."),
    ("Your other settings stay as they are. It asks for permission the first time you use it.", "このファイルだけを読み込みます. 初めて使うときに許可を確認します."),
    ("Your current settings are replaced. A copy is kept in {}.", "現在の設定を置き換え, 控えを{0}に残します."),
    ("Replace", "置き換える"),
    ("Exported settings to {}", "{0}に設定を書き出しました"),
    ("Imported settings from {}", "{0}から設定を読み込みました"),
    ("This .zip was not exported by Hikidashi.", "このZIPはHikidashiから書き出したものではありません."),
    ("Could not export settings: {}", "設定を書き出せませんでした: {0}"),
    ("Could not read config.toml as TOML.", "config.tomlをTOMLとして読み取れませんでした."),
    ("Could not read config.toml as Hikidashi settings.", "config.tomlをHikidashiの設定として読み取れませんでした."),
    ("Choose a Hikidashi settings file.", "Hikidashiの設定ファイルを選んでください."),
    ("Choose a ZIP destination outside the settings files.", "設定ファイルの外にZIPの保存先を選んでください."),
    ("Could not read a regular file at {}", "{0}からファイルを読み取れませんでした."),
    ("Invalid file in ZIP: {}", "ZIPに読み込めない名前や種類のファイルがあります: {0}"),
    ("Duplicate file in ZIP: {}", "ZIPに同じ名前のファイルがあります: {0}"),
    ("Unsupported file name: {}", "使えないファイル名です: {0}"),
    ("Unsupported file name.", "使えないファイル名です."),
    ("Backup folder already exists.", "同じ名前の控えのフォルダーがあります."),
    ("Cannot back up linked settings at {}.", "リンク先にある設定の控えを作れませんでした: {0}"),
    ("Cannot replace {}.", "{0}を置き換えられませんでした."),
    ("Cancel", "キャンセル"),
    ("Close", "閉じる"),
    ("Applied", "反映しました"),
    ("Copied", "コピーしました"),
    // 設定画面の拡張の区分(2026-12-14)
    ("No extensions. Put .js files in {}", "拡張がありません. {0}に.jsのファイルを置いてください."),
    ("Extensions in {}. Ones you added run only after you allow them.", "{0}にある拡張です. 自分で足した拡張は, 許可してから動きます."),
    ("Couldn't load", "読み込めません"),
    ("Open file", "ファイルを開く"),
    ("Copy error", "エラーをコピー"),
    ("Testing…", "試しています…"),
    ("No settings", "設定はありません"),
    ("Secrets are encrypted on this PC.", "秘密の値は, このPCで暗号化して保存します."),
    ("Open folder", "フォルダーを開く"),
    ("Test", "試す"),
    ("Allowed {}: reads files", "{0}に許可: ファイルを読む"),
    ("Allowed {}: reads the clipboard and reads files", "{0}に許可: クリップボードとファイルを読む"),
    ("Allowed {}: sends what you type to {}, reads the clipboard and reads files", "{0}に許可: 打った文字を{1}に送り, クリップボードとファイルを読む"),
    ("Allowed {}: sends what you type to {} and reads files", "{0}に許可: 打った文字を{1}に送り, ファイルを読む"),
    ("Allowed {}: reads the clipboard", "{0}に許可: クリップボードを読む"),
    ("Allowed {}: sends what you type to {} and reads the clipboard", "{0}に許可: 打った文字を{1}に送り, クリップボードを読む"),
    ("Allowed {}: sends what you type to {}", "{0}に許可: 打った文字を{1}に送る"),
    ("Allowed {}: reads {}", "{0}に許可: {1}を読む"),
    ("Allowed {}", "{0}に許可"),
    ("Choose the file for {} ({})", "{0}({1})のファイルを選ぶ"),
    ("Choose the folder for {} ({})", "{0}({1})のフォルダーを選ぶ"),
    ("Choose the file for {}", "{0}のファイルを選ぶ"),
    ("Choose the folder for {}", "{0}のフォルダーを選ぶ"),
    ("{} reads this file. Choosing it allows {} to read it.", "{0}はこのファイルを読みます. 選ぶと{1}に読み取りを許可します."),
    ("{} reads this folder. Choosing it allows {} to read it.", "{0}はこのフォルダーを読みます. 選ぶと{1}に読み取りを許可します."),
    ("Press Enter to allow. Nothing is read until you do.", "Enterで許可します. 許可するまでファイルは読みません."),
    ("Choose…", "選ぶ…"),
    ("Change…", "変更…"),
    ("CSV, TSV, text (*.csv;*.tsv;*.txt)", "CSV, TSV, テキスト (*.csv;*.tsv;*.txt)"),
    ("All files (*.*)", "すべてのファイル (*.*)"),
    ("Location", "場所"),
    ("Status", "状態"),
    ("Choose another file for the selected row.", "選んだ行のファイルを選び直します."),
    ("Read {} · {} rows", "{0}に読み込み · {1}行"),
    ("Not chosen", "未選択"),
    ("Can't reach", "接続できません"),
    ("Can't find", "見つかりません"),
    ("Can't find {} · showing the list from {} · choose it again in Settings", "{0}が見つかりません · {1}の一覧を表示中 · 設定で選び直してください"),
    ("Can't reach {} · showing the list from {}", "{0}に接続できません · {1}の一覧を表示中"),
    ("Can't reach {}", "{0}に接続できません"),
    ("Can't find {}", "{0}が見つかりません"),
    ("{} isn't reachable. Press Enter to choose another file.", "{0}に接続できません. Enterで別のファイルを選びます."),
    ("{} isn't reachable. Press Enter to choose another folder.", "{0}に接続できません. Enterで別のフォルダーを選びます."),
    ("Press Enter to choose the file again.", "Enterでファイルを選び直します."),
    ("Press Enter to choose the folder again.", "Enterでフォルダーを選び直します."),
    ("Could not choose the location: {}", "場所を選べませんでした: {0}"),
    ("The selected path contains unsupported characters.", "選んだパスに使えない文字が含まれています."),
    ("The selected path must be absolute.", "絶対パスを選んでください."),
    ("Revoke", "取り消す"),
    ("Show", "表示"),
    ("Hide", "隠す"),
    ("Nothing is sent until you allow it.", "許可するまで何も送りません."),
    ("Allow", "許可する"),
    ("Needs setup", "要設定"),
    ("Not allowed", "未許可"),
    ("Error", "エラー"),
    ("Off", "オフ"),
    ("Hikidashi Settings", "Hikidashiの設定"),
    ("Some changes are not applied. Close anyway?", "反映していない変更があります. このまま閉じますか?"),
    ("config.toml has a mistake. Replace it with the settings shown here? The old file is kept as config.toml.bak.", "config.tomlに書き間違いがあります. ここに出ている設定で置き換えますか? 前のファイルはconfig.toml.bakに残します."),
    ("Copy a prompt for an AI, with all your current settings? It includes folder names and web addresses.", "AIに設定を直してもらうための文を, 今の設定ごとコピーしますか? フォルダーの場所やWebのアドレスも入ります."),
    ("Programs", "プログラム"),
    ("Choose a folder to search", "探すフォルダーを選ぶ"),
    ("Choose a folder to skip", "外すフォルダーを選ぶ"),
    ("Choose a folder with apps", "アプリのあるフォルダーを選ぶ"),
    // 知らせ
    ("Type a word without spaces.", "空白のない語を打ってください."),
    ("Choose or type the app name.", "アプリの名前を選ぶか打ってください."),
    ("\"{}\" is already an alias.", "「{0}」はもうエイリアスにあります."),
    ("Type the web address.", "アドレスを打ってください."),
    ("Type the command.", "コマンドを打ってください."),
    ("Choose or type the file.", "ファイルを選ぶか打ってください."),
    ("Choose or type the folder.", "フォルダーを選ぶか打ってください."),
    ("Type a name.", "名前を打ってください."),
    ("Type where the .exe is (only VS Code, WezTerm and Windows Terminal are found automatically).", ".exeの場所を打ってください(自動で探すのはVS Code, WezTerm, Windows Terminalだけです)."),
    ("\"{}\" is already in the list.", "「{0}」はもう一覧にあります."),
    ("Cannot save config.toml: {}", "config.tomlを保存できません: {0}"),
    ("{}. Defaults are shown.", "{0}. 初期値を出しています."),
    ("Keyword for {} cannot contain spaces.", "{0}のキーワードに空白は使えません."),
    ("Keyword \"{}\" is used twice.", "キーワード「{0}」が2回使われています."),
    ("Alias \"{}\" cannot be empty or contain spaces.", "エイリアス「{0}」は空にできず, 空白も使えません."),
    ("Alias \"{}\" needs an app name.", "エイリアス「{0}」にアプリの名前がありません."),
    ("Command name \"{}\" cannot be empty or contain spaces.", "コマンドの名前「{0}」は空にできず, 空白も使えません."),
    ("Command \"{}\" is listed twice.", "コマンド「{0}」が2回あります."),
    ("Command \"{}\" needs either a URL or a command to run.", "コマンド「{0}」には, URLか実行するコマンドのどちらか1つが要ります."),
    ("Each \"Open with\" app needs a name.", "「別のアプリで開く」のアプリには名前が要ります."),
    ("\"Open with\" app \"{}\" is listed twice.", "「別のアプリで開く」のアプリ「{0}」が2回あります."),
    ("Terminal \"{}\" is not in the \"Open with\" list.", "ターミナル「{0}」が「別のアプリで開く」の一覧にありません."),
    ("Key for {} must look like \"Ctrl+Enter\" (Ctrl, Shift, Alt and Enter).", "{0}のキーは「Ctrl+Enter」のように書いてください(Ctrl, Shift, AltとEnter)."),
    ("Key {} is used twice.", "キー{0}が2回使われています."),
    ("A fallback needs a name.", "名前を打ってください."),
    ("Fallback \"{}\" needs a URL with {q}.", "「{0}」のURLはhttp://またはhttps://で始め, {q}を入れてください."),
    ("Fallback \"{}\" is listed twice.", "「{0}」はもう一覧にあります."),
    ("The fallback is no longer in the list.", "一覧にこの行が見つかりません."),
    ("Unknown actions menu item \"{}\" for {}.", "{1}の操作メニューに知らない項目「{0}」があります."),
    // Outlookの予定(K62). ランチャーの行と`→`のメニューは英語のまま出す(K1). 知らせはこの表で日本語にする
    ("Search your Outlook calendar", "Outlookの予定を探す"),
    ("Reading Outlook…", "Outlookを読んでいます…"),
    ("Updating from Outlook…", "Outlookから読み直しています…"),
    ("Could not read Outlook · showing appointments read at {}", "Outlookを読めませんでした · {0}に読んだ予定です"),
    ("Outlook is not available", "Outlookを使えません"),
    ("Outlook is not installed", "Outlookが入っていません"),
    ("Could not start or connect to Outlook", "Outlookを起動できないか, つなげません"),
    ("Could not read the calendar", "予定表を読めません"),
    ("Could not open the appointment", "予定を開けません"),
    ("Cannot open the appointment in Outlook: {}", "Outlookで予定を開けません: {0}"),
    ("No appointments in the past 7 days or the next 14 days", "7日前から14日後までに予定はありません"),
    ("Open in Outlook", "Outlookで開く"),
    ("Today", "今日"),
    ("Yesterday", "昨日"),
    ("Tomorrow", "明日"),
    ("All day", "終日"),
    ("Sun", "日"),
    ("Mon", "月"),
    ("Tue", "火"),
    ("Wed", "水"),
    ("Thu", "木"),
    ("Fri", "金"),
    ("Sat", "土"),
    // トレイのメニュー
    ("Show Hikidashi", "Hikidashiを出す"),
    ("Change hotkey…", "ホットキーを変える…"),
    ("Start with Windows", "Windowsと一緒に起動"),
    ("Rebuild index", "索引を作り直す"),
    ("Settings", "設定"),
    ("Manual", "マニュアル"),
    ("The manual was not found. The docs folder (docs\\manual.html) that comes with Hikidashi.exe is needed. If you moved only the exe, move the docs folder next to it.", "マニュアルが見つかりません. Hikidashi.exeと一緒に配ったdocsフォルダー(docs\\manual.html)が要ります. exeだけを移したときは, docsフォルダーもexeの隣に置いてください."),
    ("Cannot open the manual: {}", "マニュアルを開けません: {0}"),
    ("Quit", "終了"),
];
