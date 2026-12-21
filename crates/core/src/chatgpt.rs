//! ChatGPTの入力欄に入った文の判定.

/// 貼り付けた文と, 入力欄から読み取った文を同じ形にする
pub fn normalize_input(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let text: String = text
        .chars()
        .filter(|c| !matches!(c, '\u{200b}'..='\u{200d}' | '\u{2060}' | '\u{feff}'))
        .collect();
    text.trim().split('\n').map(str::trim_end).collect::<Vec<_>>().join("\n")
}

pub fn input_matches_question(input: &str, question: &str) -> bool {
    let question = normalize_input(question);
    !question.is_empty() && normalize_input(input) == question
}

/// 送る前に, 使う人がChatGPTの入力欄を変えた(打ち足した)かを見る(X66, X71).
/// ChatGPTは入れた文を段落に組み直し(段落の間に空行が入る), 箇条書きの`- `や見出しの`#`などの記号を消して整えるので,
/// 完全な一致では見ない. 空白と改行を除いた字が, 送る文の字を順に拾って作れるなら(送る文から字を消しただけなら)変えていないとみなす.
/// 送る文にない字が入っていれば, 使う人が打ち足したとみなす. 使う人が字を消しただけのときは見分けられない
pub fn input_has_extra_text(input: &str, question: &str) -> bool {
    let visible = |c: &char| !c.is_whitespace() && !matches!(c, '\u{200b}'..='\u{200d}' | '\u{2060}' | '\u{feff}');
    let mut question = question.chars().filter(visible);
    input.chars().filter(visible).any(|c| !question.any(|q| q == c))
}

/// 入れた文が入力欄に入ったか. ChatGPTが記号を消して整えるので完全な一致では見ず, 送る文にない字がなく,
/// 空白と改行を除いた字の数が送る文の9割以上なら入ったとみなす(読み込みの途中で一部しか入らなかったときは入れ直す. X71)
pub fn input_has_question(input: &str, question: &str) -> bool {
    let count = |t: &str| t.chars().filter(|c| !c.is_whitespace() && !matches!(c, '\u{200b}'..='\u{200d}' | '\u{2060}' | '\u{feff}')).count();
    let (got, want) = (count(input), count(question));
    want > 0 && got * 10 >= want * 9 && !input_has_extra_text(input, question)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extra_text_is_only_what_the_question_does_not_have() {
        let question = "## PAの方式\n- 端末用\n- 効率を上げたい\n\n1行目\r\n2行目";
        // ChatGPTが段落の間に空行を入れ, 記号を消した形は変えていない
        assert!(!input_has_extra_text("PAの方式\n\n端末用\n\n効率を上げたい\n\n1行目\n\n2行目", question));
        assert!(!input_has_extra_text(question, question));
        assert!(!input_has_extra_text("", question));
        // 打ち足した字があれば変えた
        assert!(input_has_extra_text("PAの方式\n端末用\n効率を上げたい\n1行目\n2行目 追加", question));
        assert!(input_has_extra_text("猫犬", "猫"));
        // 字の順が入れ替わったものも変えた
        assert!(input_has_extra_text("犬猫", "猫犬"));
    }

    #[test]
    fn question_is_in_when_almost_all_of_it_is_there() {
        let question = "- 端末用のPAで, 平均出力の効率を上げたいです.\n- バックオフは8dB";
        assert!(input_has_question("端末用のPAで, 平均出力の効率を上げたいです.\n\nバックオフは8dB", question));
        assert!(!input_has_question("端末用のPAで", question));
        assert!(!input_has_question("", question));
        assert!(!input_has_question("端末用のPAで, 平均出力の効率を上げたいです.\nバックオフは8dB 追加", question));
    }

    #[test]
    fn pasted_question_comparison_ignores_line_endings_and_invisible_padding() {
        let question = " 猫  \r\n  犬\r\n鳥\t ";
        assert!(input_matches_question("猫\n  犬\n鳥", question));
        assert!(input_matches_question("\u{feff}猫\u{200b} \r  犬\t\n鳥\u{2060}", question));
        assert!(!input_matches_question("猫\n  犬\n魚", question));
        assert!(!input_matches_question("猫\n犬\n鳥", question));
        assert!(!input_matches_question("", " \u{200b} "));
    }
}
