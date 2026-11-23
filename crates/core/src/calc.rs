//! 進数の変換とRFの計算(H5, K6). 結果の行は`Enter`でコピーする.

use std::f64::consts::PI;

/// 計算結果の1行. `value`は画面に出す文字, `copy`はコピーする文字, `note`は2行目の説明.
#[derive(Debug, Clone, PartialEq)]
pub struct CalcRow {
    pub value: String,
    pub copy: String,
    pub note: String,
    /// 進数の変換のときの種類(`hex`, `dec`, `bin`)
    pub base: Option<&'static str>,
}

/// 計算の結果. `top`がtrueなら検索結果より上に出す(K6: 印付きの数やRFの計算).
#[derive(Debug, Clone, PartialEq)]
pub struct Calc {
    pub rows: Vec<CalcRow>,
    pub top: bool,
}

fn row(value: String, note: &str) -> CalcRow {
    CalcRow { copy: value.clone(), value, note: note.to_string(), base: None }
}

/// SI接頭辞を付けて有効数字4桁で書く(例: `150.8 Ω`, `10 mW`).
pub fn fmt_si(v: f64, unit: &str) -> String {
    if !v.is_finite() {
        return format!("{v} {unit}");
    }
    const PRE: [(f64, &str); 9] =
        [(1e12, "T"), (1e9, "G"), (1e6, "M"), (1e3, "k"), (1.0, ""), (1e-3, "m"), (1e-6, "µ"), (1e-9, "n"), (1e-12, "p")];
    if v == 0.0 {
        return format!("0 {unit}");
    }
    for (f, p) in PRE {
        if v.abs() >= f * 0.99995 {
            return format!("{} {}{}", sig4(v / f), p, unit);
        }
    }
    format!("{:.3e} {}", v, unit)
}

/// 有効数字4桁. 末尾の0は消す.
fn sig4(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    let digits = 4 - 1 - v.abs().log10().floor() as i32;
    let s = if digits > 0 { format!("{:.*}", digits as usize, v) } else { format!("{:.0}", v) };
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

fn fixed2(v: f64) -> String {
    format!("{v:.2}")
}

/// 単位の前の接頭辞の倍率
fn si_prefix(p: &str) -> Option<f64> {
    Some(match p {
        "" => 1.0,
        "p" => 1e-12,
        "n" => 1e-9,
        "u" | "µ" | "μ" => 1e-6,
        "m" => 1e-3,
        "k" | "K" => 1e3,
        "M" => 1e6,
        "G" | "g" => 1e9,
        "T" => 1e12,
        _ => return None,
    })
}

/// `10nH`, `2.4GHz`, `-3dBm`のような「数 + 接頭辞 + 単位」を読む. 単位は大文字小文字を区別しない.
fn quantity(s: &str, unit: &str) -> Option<f64> {
    let s = s.trim();
    let lower = s.to_ascii_lowercase();
    let ul = unit.to_ascii_lowercase();
    if !lower.ends_with(&ul) {
        return None;
    }
    let body = s[..s.len() - unit.len()].trim_end();
    let num_end = body
        .char_indices()
        .find(|(i, c)| !(c.is_ascii_digit() || *c == '.' || (*i == 0 && (*c == '-' || *c == '+'))))
        .map(|(i, _)| i)
        .unwrap_or(body.len());
    let num: f64 = body[..num_end].parse().ok()?;
    let pre = body[num_end..].trim();
    // "m"(ミリ)と"M"(メガ)は区別する. 周波数のmHzは使わないのでMHzとして扱う
    let f = if unit.eq_ignore_ascii_case("hz") && pre == "m" { 1e6 } else { si_prefix(pre)? };
    Some(num * f)
}

fn plain_number(s: &str) -> Option<f64> {
    let s = s.trim();
    if s.is_empty() || !s.chars().all(|c| c.is_ascii_digit() || c == '.' || c == '-' || c == '+') {
        return None;
    }
    s.parse().ok()
}

/// 16進数・10進数・2進数. `2024`のように数字だけなら下に, `0x1F`や`0b101`なら上に出す(K6).
fn radix(s: &str) -> Option<Calc> {
    let t: String = s.trim().chars().filter(|c| *c != '_' && *c != ' ').collect();
    let lower = t.to_ascii_lowercase();
    let (v, marked) = if let Some(h) = lower.strip_prefix("0x") {
        (u128::from_str_radix(h, 16).ok()?, true)
    } else if let Some(b) = lower.strip_prefix("0b") {
        (u128::from_str_radix(b, 2).ok()?, true)
    } else if let Some(h) = lower.strip_suffix('h').filter(|h| !h.is_empty() && h.chars().all(|c| c.is_ascii_hexdigit())) {
        // 1Fh の形(データシートでよく見る)
        (u128::from_str_radix(h, 16).ok()?, true)
    } else if !t.is_empty() && t.chars().all(|c| c.is_ascii_digit()) && t == s.trim() {
        (t.parse::<u128>().ok()?, false)
    } else {
        return None;
    };
    let hex = format!("0x{v:X}");
    let mut bin = format!("{v:b}");
    while bin.len() % 4 != 0 {
        bin.insert(0, '0');
    }
    let grouped: Vec<&str> = (0..bin.len()).step_by(4).map(|i| &bin[i..i + 4]).collect();
    let rows = vec![
        CalcRow { value: hex.clone(), copy: hex, note: "hex".into(), base: Some("hex") },
        CalcRow { value: v.to_string(), copy: v.to_string(), note: "dec".into(), base: Some("dec") },
        CalcRow { value: grouped.join(" "), copy: format!("0b{bin}"), note: "bin".into(), base: Some("bin") },
    ];
    Some(Calc { rows, top: marked })
}

/// L・Cの組み合わせを読む. 区切りは空白, `,`, `&`.
fn l_and_c(s: &str) -> Option<(f64, f64)> {
    let parts: Vec<&str> = s.split([' ', ',', '&']).filter(|p| !p.is_empty()).collect();
    if parts.len() != 2 {
        return None;
    }
    let (a, b) = (parts[0], parts[1]);
    if let (Some(l), Some(c)) = (quantity(a, "H"), quantity(b, "F")) {
        return Some((l, c));
    }
    if let (Some(c), Some(l)) = (quantity(a, "F"), quantity(b, "H")) {
        return Some((l, c));
    }
    None
}

fn reflection_rows(g: f64, rows: &mut Vec<CalcRow>, skip: &str) {
    let vswr = (1.0 + g) / (1.0 - g);
    let rl = -20.0 * g.max(1e-12).log10();
    let ml = -10.0 * (1.0 - g * g).max(1e-12).log10();
    if skip != "vswr" {
        rows.push(row(sig4(vswr), "VSWR"));
    }
    if skip != "rl" {
        rows.push(row(format!("{} dB", fixed2(rl)), "Return loss"));
    }
    if skip != "gamma" {
        rows.push(row(format!("{:.3}", g), "|Γ| reflection coefficient"));
    }
    rows.push(row(format!("{} %", fixed2(g * g * 100.0)), "Reflected power"));
    rows.push(row(format!("{} dB", sig4(ml)), "Mismatch loss"));
}

/// RFの計算. 合わなければNone.
fn rf(s: &str) -> Option<Calc> {
    let t = s.trim();
    let lower = t.to_ascii_lowercase();
    let mut rows = Vec::new();

    // リアクタンス: 10nH@2.4GHz, 1pF@2.4GHz
    if let Some((left, right)) = t.split_once('@') {
        let f = quantity(right, "Hz")?;
        if let Some(l) = quantity(left, "H") {
            rows.push(row(fmt_si(2.0 * PI * f * l, "Ω"), "XL = 2πfL"));
        } else if let Some(c) = quantity(left, "F") {
            rows.push(row(fmt_si(1.0 / (2.0 * PI * f * c), "Ω"), "XC = 1/(2πfC)"));
        } else {
            return None;
        }
        return Some(Calc { rows, top: true });
    }
    // 共振周波数: 10nH 1pF
    if let Some((l, c)) = l_and_c(t) {
        rows.push(row(fmt_si(1.0 / (2.0 * PI * (l * c).sqrt()), "Hz"), "Resonant frequency f0 = 1/(2π√LC)"));
        return Some(Calc { rows, top: true });
    }
    if let Some(v) = quantity(t, "dBm") {
        let w = 10f64.powf(v / 10.0) / 1000.0;
        rows.push(row(fmt_si(w, "W"), "Power"));
        rows.push(row(format!("{} dBW", fixed2(v - 30.0)), "dBW"));
        return Some(Calc { rows, top: true });
    }
    if lower.ends_with("dbw") {
        let v = quantity(t, "dBW")?;
        rows.push(row(fmt_si(10f64.powf(v / 10.0), "W"), "Power"));
        rows.push(row(format!("{} dBm", fixed2(v + 30.0)), "dBm"));
        return Some(Calc { rows, top: true });
    }
    if let Some(v) = quantity(t, "dB") {
        rows.push(row(format!("x{}", sig4(10f64.powf(v / 10.0))), "Power ratio"));
        rows.push(row(format!("x{}", sig4(10f64.powf(v / 20.0))), "Voltage ratio"));
        return Some(Calc { rows, top: true });
    }
    if !lower.ends_with("dbm") && !lower.ends_with("db") {
        if let Some(w) = quantity(t, "W") {
            if w > 0.0 {
                rows.push(row(format!("{} dBm", fixed2(10.0 * (w * 1000.0).log10())), "dBm"));
                rows.push(row(format!("{} dBW", fixed2(10.0 * w.log10())), "dBW"));
                return Some(Calc { rows, top: true });
            }
        }
    }
    // 倍率→dB: x2, 2x
    let ratio = lower.strip_prefix('x').or_else(|| lower.strip_suffix('x')).and_then(plain_number);
    if let Some(r) = ratio.filter(|r| *r > 0.0) {
        rows.push(row(format!("{} dB", fixed2(10.0 * r.log10())), "As power ratio"));
        rows.push(row(format!("{} dB", fixed2(20.0 * r.log10())), "As voltage ratio"));
        return Some(Calc { rows, top: true });
    }
    // VSWR, リターンロス, |Γ|
    let after = |keys: &[&str]| -> Option<f64> {
        for k in keys {
            if let Some(rest) = lower.strip_prefix(k) {
                let rest = rest.trim_start_matches([' ', '=', ':']);
                let rest = rest.trim_end_matches("db").trim();
                if let Some(v) = plain_number(rest) {
                    return Some(v);
                }
            }
        }
        None
    };
    if let Some(v) = after(&["vswr"]) {
        if v >= 1.0 {
            reflection_rows((v - 1.0) / (v + 1.0), &mut rows, "vswr");
            return Some(Calc { rows, top: true });
        }
    }
    if let Some(v) = after(&["rl", "return loss"]) {
        let rl = v.abs();
        reflection_rows(10f64.powf(-rl / 20.0), &mut rows, "rl");
        return Some(Calc { rows, top: true });
    }
    if let Some(v) = after(&["gamma", "γ", "|γ|", "g"]) {
        if (0.0..1.0).contains(&v) {
            reflection_rows(v, &mut rows, "gamma");
            return Some(Calc { rows, top: true });
        }
    }
    None
}

/// 入力が計算の形なら結果を返す.
pub fn evaluate(input: &str) -> Option<Calc> {
    let t = input.trim();
    if t.is_empty() || t.len() > 64 {
        return None;
    }
    radix(t).or_else(|| rf(t))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vals(s: &str) -> Vec<String> {
        evaluate(s).unwrap().rows.into_iter().map(|r| r.value).collect()
    }

    #[test]
    fn radix_conversion() {
        let c = evaluate("2024").unwrap();
        assert!(!c.top);
        assert_eq!(vals("2024"), vec!["0x7E8", "2024", "0111 1110 1000"]);
        assert_eq!(c.rows[2].copy, "0b011111101000");
        let c = evaluate("0x1F").unwrap();
        assert!(c.top);
        assert_eq!(vals("0x1F"), vec!["0x1F", "31", "0001 1111"]);
        assert_eq!(vals("0b101"), vec!["0x5", "5", "0101"]);
        assert_eq!(vals("1Fh"), vec!["0x1F", "31", "0001 1111"]);
        assert!(evaluate("12ab").is_none());
    }

    #[test]
    fn reactance_and_resonance() {
        assert_eq!(vals("10nH@2.4GHz"), vec!["150.8 Ω"]);
        assert_eq!(vals("1pF@2.4GHz"), vec!["66.31 Ω"]);
        assert_eq!(vals("10nH 1pF"), vec!["1.592 GHz"]);
        assert_eq!(vals("1pF, 10nH"), vec!["1.592 GHz"]);
    }

    #[test]
    fn power() {
        assert_eq!(vals("10dBm"), vec!["10 mW", "-20.00 dBW"]);
        assert_eq!(vals("-30 dBm"), vec!["1 µW", "-60.00 dBW"]);
        assert_eq!(vals("1W"), vec!["30.00 dBm", "0.00 dBW"]);
        assert_eq!(vals("100mW"), vec!["20.00 dBm", "-10.00 dBW"]);
        assert_eq!(vals("3dB"), vec!["x1.995", "x1.413"]);
        assert_eq!(vals("x2"), vec!["3.01 dB", "6.02 dB"]);
    }

    #[test]
    fn reflection() {
        let v = vals("vswr 1.5");
        assert_eq!(v[0], "13.98 dB");
        assert_eq!(v[1], "0.200");
        assert_eq!(v[2], "4.00 %");
        let v = vals("rl 20");
        assert_eq!(v[0], "1.222");
        let v = vals("gamma 0.2");
        assert_eq!(v[0], "1.5");
    }

    #[test]
    fn not_calc() {
        assert!(evaluate("pwpt").is_none());
        assert!(evaluate("report 2024").is_none());
        assert!(evaluate("dB").is_none());
    }
}
