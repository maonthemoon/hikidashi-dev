//! 許可の箱とスクリプトの確認の箱の行を折り返す(X44, X48).
//! 折るのは空白と`\`の後ろだけ. 1つの語が1行に入らないときだけ, 文字の間で折る.
//! 続きの行は`indent`(許可の箱では`Runs `の幅, スクリプトでは4文字)から始める.

/// 折り返したあとの1行の中の, 同じ書き方の続き
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece<S> {
    pub text: String,
    pub style: S,
    /// 行の左端からの位置
    pub x: i32,
}

/// `segments`(文字と書き方の組)を幅`width`で折り返す. `measure`は文字の幅を返す.
/// 中身が空でも1行(空の行)を返す.
pub fn wrap<S: Copy + PartialEq>(segments: &[(&str, S)], width: i32, indent: i32, measure: impl Fn(&str, S) -> i32) -> Vec<Vec<Piece<S>>> {
    let indent = indent.clamp(0, (width / 2).max(0));
    let mut lines: Vec<Vec<Piece<S>>> = vec![vec![]];
    let mut x = 0;
    let mut start = 0;
    let push = |lines: &mut Vec<Vec<Piece<S>>>, text: &str, style: S, at: i32| {
        let line = lines.last_mut().unwrap();
        match line.last_mut() {
            Some(last) if last.style == style => last.text.push_str(text),
            _ => line.push(Piece { text: text.to_string(), style, x: at }),
        }
    };
    for (text, style) in segments {
        for atom in atoms(text) {
            let fit = measure(atom.trim_end_matches(' '), *style);
            // どの行にも入らない長い語は, 今の行から文字の間で折る(空の行を作らないため)
            let too_long = fit > width - indent;
            if !too_long && x + fit > width && x > start {
                lines.push(vec![]);
                x = indent;
                start = indent;
            }
            if x + fit <= width {
                push(&mut lines, atom, *style, x);
                x += measure(atom, *style);
                continue;
            }
            // 1行に入らない長い語: 文字の間で折る
            for ch in atom.chars() {
                let s = ch.encode_utf8(&mut [0u8; 4]).to_string();
                let w = measure(&s, *style);
                if x + w > width && x > start {
                    lines.push(vec![]);
                    x = indent;
                    start = indent;
                }
                push(&mut lines, &s, *style, x);
                x += w;
            }
        }
    }
    lines
}

/// 折ってよい所(空白と`\`の後ろ)で区切る
fn atoms(text: &str) -> Vec<&str> {
    let mut out = vec![];
    let mut begin = 0;
    for (i, c) in text.char_indices() {
        if c == ' ' || c == '\\' {
            let end = i + c.len_utf8();
            // 続く空白は前の区切りにまとめる
            if c == ' ' && text[end..].starts_with(' ') {
                continue;
            }
            out.push(&text[begin..end]);
            begin = end;
        }
    }
    if begin < text.len() {
        out.push(&text[begin..]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // 1文字を10の幅とする
    fn m(s: &str, _: u8) -> i32 {
        s.chars().count() as i32 * 10
    }

    fn texts(lines: &[Vec<Piece<u8>>]) -> Vec<String> {
        lines.iter().map(|l| l.iter().map(|p| p.text.as_str()).collect::<String>()).collect()
    }

    #[test]
    fn short_line_stays_one_line() {
        let lines = wrap(&[("Runs ", 0), ("git.exe status", 1)], 300, 50, m);
        assert_eq!(texts(&lines), ["Runs git.exe status"]);
        assert_eq!(lines[0], [Piece { text: "Runs ".into(), style: 0, x: 0 }, Piece { text: "git.exe status".into(), style: 1, x: 50 }]);
    }

    #[test]
    fn breaks_after_spaces_and_backslashes_and_hangs_under_the_label() {
        // 幅22文字. 続きの行はRunsの後ろ(5文字)から
        let lines = wrap(&[("Runs ", 0), (r#"C:\Program Files\Tool\run.exe --out D:\x"#, 1)], 220, 50, m);
        assert_eq!(texts(&lines), [r"Runs C:\Program Files\", r"Tool\run.exe ", r"--out D:\x"]);
        assert!(lines[1..].iter().all(|l| l[0].x == 50));
        // 語の途中の-では折らない
        assert!(texts(&lines).iter().all(|t| !t.ends_with('-')));
    }

    #[test]
    fn trailing_space_does_not_force_a_break() {
        // "abcd "の空白を除くと幅にちょうど入る
        let lines = wrap(&[("abcd efgh", 0)], 40, 0, m);
        assert_eq!(texts(&lines), ["abcd ", "efgh"]);
        let lines = wrap(&[("abcd", 0)], 40, 0, m);
        assert_eq!(texts(&lines), ["abcd"]);
    }

    #[test]
    fn a_word_longer_than_the_line_breaks_between_letters() {
        let lines = wrap(&[("x ", 0), ("abcdefghij", 1)], 50, 20, m);
        assert_eq!(texts(&lines), ["x abc", "def", "ghi", "j"]);
        assert_eq!(lines[1][0].x, 20);
    }

    #[test]
    fn styles_stay_apart_and_suffix_follows() {
        let lines = wrap(&[("Runs ", 0), ("a.exe", 1), (" · runs while you type", 2)], 1000, 50, m);
        assert_eq!(lines[0].iter().map(|p| (p.style, p.x)).collect::<Vec<_>>(), [(0, 0), (1, 50), (2, 100)]);
    }

    #[test]
    fn empty_and_japanese() {
        assert_eq!(texts(&wrap::<u8>(&[], 100, 0, m)), [""]);
        assert_eq!(texts(&wrap(&[("", 0)], 100, 0, m)), [""]);
        // 空白のない日本語は文字の間で折る
        assert_eq!(texts(&wrap(&[("あいうえおかきくけこ", 0)], 40, 0, m)), ["あいうえ", "おかきく", "けこ"]);
    }
}
