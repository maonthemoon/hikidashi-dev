use super::*;

#[test]
fn bundled_workspace_examples_validate_restore_and_search_order() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extensions/workspace.js");
    let report = test_extension(&path, &TestOptions::default());
    assert_eq!(report.examples.len(), 6, "{report}");
    assert!(report.examples.iter().all(|example| example.ok), "{report}");
    let titles = |i: usize| report.examples[i].rows.iter().map(|row| row.title.as_str()).collect::<Vec<_>>();
    assert_eq!(titles(0), ["午後の会議", "測定の日", "Save current layout…"]);
    assert_eq!(titles(1), ["Save current layout as “測定”", "測定の日"]);
    assert_eq!(titles(3), ["Replace “午後の会議”", "午後の会議"]);
    assert!(report.examples[5].ok, "{report}");
}
use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Sender, TryRecvError};
use std::sync::Condvar;
use std::time::Instant;

fn tmpdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("hikidashi-ext-test-{}-{}", std::process::id(), tag));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

fn mipi_host() -> ExtHost {
    ExtHost::start(vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../extensions")], None)
}

fn load_warnings(host: &ExtHost) -> Vec<(String, String)> {
    host.files().iter().flat_map(|file| {
        file.load_messages.iter().flatten().map(|warning| (file.name.clone(), warning.clone()))
    }).collect()
}

fn run(h: &ExtHost, kw: &str, q: &str, cb: Option<&str>) -> Vec<ExtRow> {
    h.search(kw, q, cb.map(|s| s.to_string()), next_gen()).recv().unwrap().rows
}

#[test]
fn meta_apiのない拡張は警告する() {
    let d = tmpdir("noapi");
    fs::write(d.join("noapi.js"), "export const meta = { keyword: \"noapi\" };\nexport function search(q) { return []; }\n").unwrap();
    let h = ExtHost::start(vec![d.clone()], None);
    assert_eq!(load_warnings(&h), [("noapi".into(), "meta.api is missing. Add api: 1 to meta.".into())]);
    let _ = fs::remove_dir_all(&d);
}

fn next_gen() -> u64 {
    use std::sync::atomic::AtomicU64;
    static G: AtomicU64 = AtomicU64::new(1);
    G.fetch_add(1, Ordering::SeqCst)
}

#[test]
fn 見本の拡張を読んで行が返る() {
    let h = mipi_host();
    assert!(h.errors().is_empty(), "{:?}", h.errors());
    // 同梱の拡張は全部 meta.api を書く(書かないと起動のたびにログに警告が出る. 2026-12-14)
    assert!(load_warnings(&h).is_empty(), "{:?}", load_warnings(&h));
    let l = h.list();
    assert_eq!(l.len(), 5);
    let mipi = l.iter().find(|meta| meta.name == "mipi").unwrap();
    assert_eq!(mipi.keyword, "mipi");
    assert_eq!(mipi.title, "MIPI RFFE");
    assert!(mipi.clipboard);
    let rows = run(&h, "mipi", "6 w 1C 38", None);
    assert_eq!(rows[0].copy, "1001100101110010011100000");
}

/// 帯の箱を`名前:ビット`で並べる
fn band(rows: &[ExtRow]) -> String {
    rows.iter().flat_map(|r| &r.band).map(|g| format!("{}{}:{}", if g.gap { "| " } else { "" }, g.label, g.bits)).collect::<Vec<_>>().join(" ")
}

fn titles(rows: &[ExtRow]) -> Vec<&str> {
    rows.iter().filter(|r| r.band.is_empty()).map(|r| r.title.as_str()).collect()
}

fn copies(row: &ExtRow) -> Vec<(&str, &str)> {
    row.copies.iter().map(|c| (c.label.as_str(), c.text.as_str())).collect()
}

#[test]
fn mipiのビット列を分ける() {
    let h = mipi_host();
    let r = run(&h, "mipi", "10 0110 010 11100 1 00111000 0 0", None);
    let summary = "Register Write · SA 0x6 · Addr 0x1C · Data 0x38";
    let bits = "1001100101110010011100000";
    assert_eq!(band(&r), "SSC:10 | SA:0110 CMD:010 ADDR:11100 P:1 | DATA:00111000 P:0 | B:0");
    assert_eq!(titles(&r), vec![summary]);
    assert_eq!(r[1].subtitle, "SSC + 23 bits · parity OK");
    assert_eq!(
        r[0].band.iter().map(|s| s.kind.as_str()).collect::<Vec<_>>(),
        ["ssc", "sa", "cmd", "addr", "p", "data", "p", "b"],
    );
    for row in &r {
        assert_eq!(row.copy, summary);
        assert!(row.hint.is_none());
        assert!(!row.bad);
        assert_eq!(copies(row), vec![
            ("Copy  Register Write · SA 0x6 · Addr 0x1C · Data 0x38", summary),
            ("Copy bits  1001100101110010011100000", bits),
            ("Copy command frame", "0110010111001"),
            ("Copy address  0x1C", "0x1C"),
            ("Copy data  0x38", "0x38"),
        ]);
    }
    assert!(!format!("{r:?}").contains("PM_TRIG"));
}

#[test]
fn mipiの長さとパリティの誤り() {
    let h = mipi_host();
    let cases = [
        ("100110010111001001110000", "1 more bit (the last B)", "Register Write is SSC + 23 bits. SSC + 22 typed"),
        ("10011001011100100111000000", "1 extra bit", "Register Write is SSC + 23 bits. SSC + 24 typed"),
        ("1001100101110010011100001", "B must be 0", "The bus park cycle is 0"),
        ("10011001011100100111000", "2 more bits", "Register Write is SSC + 23 bits. SSC + 21 typed"),
    ];
    for (bits, title, sub) in cases {
        let r = run(&h, "mipi", bits, None);
        assert_eq!(r.len(), 3);
        assert_eq!((&*r[2].title, &*r[2].subtitle), (title, sub));
        assert!(r[2].bad && r[2].copy.is_empty());
    }
    let r = run(&h, "mipi", "10011001011100100111000", None);
    assert!(band(&r).ends_with("| DATA:00111000"));

    let r = run(&h, "mipi", "1001100101110010011100010", None);
    assert_eq!(r[1].subtitle, "SSC + 23 bits · parity NG · Data frame: P should be 0");
    assert_eq!(r[0].band.iter().filter(|s| s.bad).map(|s| s.label.as_str()).collect::<Vec<_>>(), ["DATA", "P"]);
    let r = run(&h, "mipi", "1001100101110000011100010", None);
    assert_eq!(r[1].subtitle, "SSC + 23 bits · parity NG · Command frame: P should be 1 · Data frame: P should be 0");

    let r = run(&h, "mipi", "0110 0101 1100 1001 1100 000", None);
    assert_eq!((&*r[0].band[0].label, &*r[0].band[0].bits), ("SSC", "01"));
    assert!(r[0].band[0].bad);
    let error = r.iter().find(|row| row.bad).unwrap();
    assert_eq!((&*error.title, &*error.subtitle), ("The SSC must be 10", "Type the bits from the SSC 10"));

    let r = run(&h, "mipi", "010110010111001001110000", None);
    assert_eq!(titles(&r)[1..], ["The SSC must be 10", "1 more bit (the last B)"]);
    assert_eq!(r[3].subtitle, "Register Write is SSC + 23 bits. SSC + 22 typed · Type the bits from the SSC 10");
    assert!(copies(&r[1])[1].1.starts_with("10"));
}

#[test]
fn mipiの複数のパリティ誤りはフレーム名で分かる() {
    let h = mipi_host();
    let mut bits = run(&h, "mipi", "6 ewl 1 0040 12 34", None)[0].copy.clone().into_bytes();
    // SSCとコマンドのあと, アドレス2つとデータ2つのPを反転する.
    for frame in bits[15..].chunks_exact_mut(9) {
        frame[8] = if frame[8] == b'0' { b'1' } else { b'0' };
    }
    let r = run(&h, "mipi", std::str::from_utf8(&bits).unwrap(), None);
    assert_eq!(
        r[1].subtitle,
        "SSC + 50 bits · parity NG · Address frame 1: P should be 1 · Address frame 2: P should be 0 · Data frame 1: P should be 1 · Data frame 2: P should be 0",
    );
    assert_eq!(copies(&r[1])[3], ("Copy address  0x0040", "0x0040"));
}

#[test]
fn mipiのコマンドフレームの途中と未知のコマンド() {
    let h = mipi_host();
    let r = run(&h, "mipi", "10", None);
    assert_eq!(band(&r), "SSC:10");
    assert_eq!(titles(&r), vec!["Next: SA"]);
    let r = run(&h, "mipi", "10 0110 0", None);
    assert_eq!(band(&r), "SSC:10 | SA:0110 CMD:0");
    assert_eq!(r[1].title, "Next: command");
    assert_eq!(r[1].subtitle, "8 more bits for the command frame (SA 4, command 8, parity 1)");
    assert!(!r[1].bad);
    let r = run(&h, "mipi", "10 0110 01011100", None);
    assert_eq!(r[1].title, "Next: P");
    assert_eq!(r[1].subtitle, "1 more bit for the command frame (SA 4, command 8, parity 1)");

    let r = run(&h, "mipi", "10 0110 00010000 0 000", None);
    assert_eq!(band(&r), "SSC:10 | SA:0110 CMD:00010000 P:0");
    assert_eq!(titles(&r), vec!["Unknown command"]);
    assert_eq!(r[1].subtitle, "Command bits 00010000");
    assert!(r[1].bad);
}

#[test]
fn mipiの値からビット列() {
    let h = mipi_host();
    let bits = "1001100101110010011100000";
    for q in ["6 w 1C 38", "sa=6 w addr=1C 38", "6 cmd=w 1C data=0x38"] {
        let r = run(&h, "mipi", q, None);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].copy, bits);
        assert_eq!(r[0].hint.as_deref(), Some("Copy SSC + 23 bits"));
        assert_eq!(copies(&r[0]), vec![
            ("Copy bits  1001100101110010011100000", bits),
            ("Copy command frame", "0110010111001"),
            ("Copy address  0x1C", "0x1C"),
            ("Copy data  0x38", "0x38"),
        ]);
    }
    let cases = [
        ("6 w0 38", "Register 0 Write · SA 0x6 · Data 0x38"),
        ("6 w 1C 38", "Register Write · SA 0x6 · Addr 0x1C · Data 0x38"),
        ("6 r 1C 38", "Register Read · SA 0x6 · Addr 0x1C · Read data 0x38"),
        ("6 ew 1 40 data=12,34", "Extended Register Write · SA 0x6 · Addr 0x40 · Data 0x12 0x34"),
        ("6 er 3 1C FFFFFFFF", "Extended Register Read · SA 0x6 · Addr 0x1C · Read data 0xFF 0xFF 0xFF 0xFF"),
        ("6 ewl bc=1 0040 data=0xA b", "Extended Register Write Long · SA 0x6 · Addr 0x0040 · Data 0x0A 0x0B"),
        ("6 erl 1 0040 AB CD", "Extended Register Read Long · SA 0x6 · Addr 0x0040 · Read data 0xAB 0xCD"),
    ];
    for (q, title) in cases {
        let r = run(&h, "mipi", q, None);
        assert!(r.iter().all(|row| !row.bad && !row.band.is_empty()), "{q}: {r:?}");
        assert!(r[0].copy.starts_with("10"));
        let back = run(&h, "mipi", &r[0].copy, None);
        assert_eq!(band(&r), band(&back), "{q}");
        assert_eq!(titles(&back), vec![title], "{q}");
        assert!(back.last().unwrap().subtitle.ends_with(" · parity OK"), "{q}");
    }

    let r = run(&h, "mipi", "6 er 3 1C FFFFFFFF", None);
    assert_eq!(r[0].copy, "10011000100011000011100001111111111111111111111111111111111110");
    assert_eq!(r[0].hint.as_deref(), Some("Copy SSC + 60 bits"));
    assert_eq!(r.len(), 2);
    assert_eq!(r[0].band.iter().find(|s| s.label == "BC").unwrap().kind, "bc");
    assert_eq!(r[1].band[0].kind, "data");
    assert!(r[1].band[0].gap);
    assert_eq!(r[1].copy, r[0].copy);

    let r = run(&h, "mipi", "6 ew F 40 000102030405060708090A0B0C0D0E0F", None);
    assert_eq!(r.len(), 4);
    assert_eq!(r.iter().map(|row| row.band.iter().filter(|s| s.kind == "data").count()).collect::<Vec<_>>(), [3, 6, 6, 1]);
}

#[test]
fn mipiの読みはデータとbcを省ける() {
    let h = mipi_host();
    let r = run(&h, "mipi", "6 er 3 1C", None);
    assert_eq!(r[0].copy, "1001100010001100001110000");
    assert_eq!(r.len(), 2);
    assert_eq!(r[1].guide[4].text, "DATA…");
    assert_eq!(r[1].guide[4].state, "now");
    assert_eq!(r[0].complete.as_deref(), Some("mipi 6 er 3 1C data="));
    assert_eq!(r[0].complete, r[1].complete);
    let backed = run(&h, "mipi", &r[0].copy, None);
    assert_eq!(titles(&backed), vec!["Extended Register Read · SA 0x6 · Addr 0x1C · 4 bytes"]);
    assert_eq!(backed[1].subtitle, "SSC + 23 bits (command only) · parity OK");

    let r = run(&h, "mipi", "6 er 3 1C ", None);
    assert_eq!(r[1].guide[4].text, "DATA…");
    assert_eq!(r[1].guide[4].state, "now");
    assert_eq!(r[1].subtitle, "DATA · Read data (hex, optional) · Tab: data=");
    assert_eq!(r[0].complete, r[1].complete);

    for (q, expected) in [
        ("6 er addr=1C FFFF", "6 er 1 1C FFFF"),
        ("6 er addr=1C", "6 er 0 1C"),
        ("6 erl addr=0040", "6 erl 0 0040"),
    ] {
        let r = run(&h, "mipi", q, None);
        assert!(!r[0].copy.is_empty(), "{q}: {r:?}");
        assert_eq!(r[0].copy, run(&h, "mipi", expected, None)[0].copy, "{q}");
    }
    let r = run(&h, "mipi", "6 r 1C", None);
    let backed = run(&h, "mipi", &r[0].copy, None);
    assert_eq!(titles(&backed), vec!["Register Read · SA 0x6 · Addr 0x1C · 1 byte"]);
}

#[test]
fn mipiの値の誤り() {
    let h = mipi_host();
    let cases = [
        ("6 er addr=1C bc=3", "bc= is out of order", "Order: sa, cmd, bc, addr, data"),
        ("6 w bc=0 1C 38", "bc= is not used by Register Write", "Order: sa, cmd, addr, data"),
        ("6 w data=38", "addr is missing", "Order: sa, cmd, addr, data"),
        ("6 ew addr=40 1234", "bc is missing", "Order: sa, cmd, bc, addr, data"),
        ("6 ew 1 40 12 data=34", "data= is out of order", "Order: sa, cmd, bc, addr, data"),
        ("er 6 3 1C", "Type the SA first", "Example: mipi 6 er 3 1C FFFFFFFF"),
        ("sa=06 w 1C 38", "sa is 0 to F", "Example: mipi 6 er 3 1C FFFFFFFF"),
        ("6 er 4 1C FFFFFFFF", "BC 4 is 5 bytes, but data is 4 bytes", "BC is the byte count − 1. For 4 bytes, type 3"),
        ("6 ew 1 40 FF", "BC 1 is 2 bytes, but data is 1 byte", "BC is the byte count − 1. For 1 byte, type 0"),
        ("6 erl 8 0040", "BC is 0 to 7", "BC is the byte count − 1 (1 to 8 bytes). To leave it out, type addr= before the address"),
        ("6 ewl 7 0040 010203040506070809", "1 to 8 bytes", "Extended Register Write Long"),
        ("6 ew 10 40 12", "BC is 0 to F", "BC is the byte count − 1 (1 to 16 bytes)"),
        ("6 w 40 12", "addr is up to 1F", "Register Write"),
        ("6 w addr=XY", "addr=XY: hex only", "Register Write"),
        ("6 w0 80", "data is 7 bits (up to 7F)", "Register 0 Write"),
        ("6 w 1 1234", "1 byte only", "Register Write"),
        ("6 cmd=xx", "cmd=xx: unknown command", "Commands: w0 w r ew er ewl erl"),
    ];
    for (q, title, subtitle) in cases {
        let r = run(&h, "mipi", q, None);
        assert_eq!(r.len(), 1, "{q}: {r:?}");
        assert_eq!((&*r[0].title, &*r[0].subtitle), (title, subtitle), "{q}");
        assert!(r[0].bad && r[0].copy.is_empty());
    }
}

#[test]
fn mipiの入力案内と種類の一覧() {
    let h = mipi_host();
    let fills = |q: &str| run(&h, "mipi", q, None).into_iter().filter_map(|r| r.fill).collect::<Vec<_>>();
    assert_eq!(fills("6 "), vec!["mipi 6 w0 ", "mipi 6 w ", "mipi 6 r ", "mipi 6 ew ", "mipi 6 er ", "mipi 6 ewl ", "mipi 6 erl "]);
    assert_eq!(fills("6 e"), vec!["mipi 6 ew ", "mipi 6 er ", "mipi 6 ewl ", "mipi 6 erl "]);
    for (q, expected) in [("6 er", vec!["er", "erl"]), ("6 w", vec!["w0", "w"]), ("6 ew", vec!["ew", "ewl"]), ("6 cmd=er", vec!["er", "erl"])] {
        let r = run(&h, "mipi", q, None);
        assert_eq!(r.iter().map(|row| row.title.as_str()).collect::<Vec<_>>(), expected, "{q}");
    }
    let r = run(&h, "mipi", "sa=0x6  cmd=e", None);
    assert_eq!(r[1].title, "er");
    assert_eq!(r[1].fill.as_deref(), Some("mipi sa=0x6  cmd=er "));
    assert_eq!(r[1].subtitle, "Extended Register Read · [bc] addr data…");
    assert_eq!(fills("sa=6 ")[0], "mipi sa=6 w0 ");

    for (q, bit) in [("1", "1"), ("1 ", "1"), ("0", "0")] {
        let r = run(&h, "mipi", q, None);
        assert_eq!(r.len(), 8);
        assert_eq!(r[0].fill.as_deref(), Some(format!("mipi {bit} w0 ").as_str()));
        assert_eq!(band(&r), format!("SSC:{bit}"));
        assert_eq!(r[7].band[0].bad, bit == "0");
    }

    let r = run(&h, "mipi", "", None);
    assert_eq!(r[0].title, "SA CMD …");
    assert_eq!(r[0].subtitle, "SA · Slave address (hex, 0 to F). Or type bits from the SSC 10 · Tab: sa=");
    assert_eq!(r[0].complete.as_deref(), Some("mipi sa="));
    let r = run(&h, "mipi", "6", None);
    assert_eq!(r[0].title, "SA CMD …");
    assert_eq!(r[0].guide[0].state, "now");
    assert_eq!(r[0].complete.as_deref(), Some("mipi 6 cmd="));
    assert!(r[0].subtitle.ends_with(" · Tab: cmd="));

    let r = run(&h, "mipi", "6 er ", None);
    assert_eq!(r[0].title, "er SA [BC] ADDR DATA…");
    assert_eq!(r[0].guide.iter().map(|s| s.state.as_str()).collect::<Vec<_>>(), ["", "done", "now", "", ""]);
    assert_eq!(r[0].subtitle, "BC · Byte count − 1 (hex, 0 to F) · Tab: bc=");
    assert_eq!(r[0].complete.as_deref(), Some("mipi 6 er bc="));
    let r = run(&h, "mipi", "6 er 3", None);
    assert_eq!((&*r[0].guide[2].text, &*r[0].guide[2].state), ("[BC]", "now"));
    assert_eq!(r[0].complete.as_deref(), Some("mipi 6 er 3 addr="));
    let r = run(&h, "mipi", "6 er bc=", None);
    assert_eq!(r[0].guide[2].state, "now");
    assert!(r[0].complete.is_none());
    assert_eq!(r[0].subtitle, "BC · Byte count − 1 (hex, 0 to F)");
    let r = run(&h, "mipi", "6 ew 1 40", None);
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].title, "ew SA BC ADDR DATA…");
    assert!(!r[0].bad && r[0].copy.is_empty());
    assert_eq!(r[0].guide[3].state, "now");
    assert_eq!(r[0].subtitle, "ADDR · Register address (hex, 00 to FF) · Tab: data=");
}

#[test]
fn mipiのクリップボードのビット列() {
    let h = mipi_host();
    let r = run(&h, "mipi", "", Some("10 0110_0101 1100\r\n1001 1100 000"));
    assert_eq!(r[0].band[0].bits, "10");
    assert_eq!(r[1].subtitle, "From the clipboard · SSC + 23 bits · parity OK");
    assert_eq!(copies(&r[1])[1].1, "1001100101110010011100000");
    let r = run(&h, "mipi", "", Some("01 0110 0101 1100 1001 1100 000"));
    assert_eq!(r[2].title, "The SSC must be 10");
    assert!(r[2].bad);
    let r = run(&h, "mipi", "", Some("10011001011100"));
    assert_eq!(r[0].title, "SA CMD …");
}

#[test]
fn mipiのデータの列だけを読む() {
    // 表のデータの列だけを写したもの. 1ビットがSCLKの1と0の2行に並ぶ
    let h = mipi_host();
    let bits = "1001100000000011011010010000000010";
    let col: String = bits.chars().flat_map(|c| [c, c]).map(|c| format!("{c}\r\n")).collect();
    let summary = "Extended Register Write · SA 0x6 · Addr 0xB4 · Data 0x00";
    let r = run(&h, "mipi", "", Some(&col));
    assert_eq!(r[1].title, summary, "{:?}", r);
    assert_eq!(r[1].subtitle, "From the clipboard · 2 rows per bit · SSC + 32 bits · parity OK");
    assert_eq!(copies(&r[1])[1].1, bits);
    // 前の何も送っていない行, 最後のBの1行がない, 後ろの0の行
    let col2 = format!("0\n0\n{}0\n0\n", &col[..col.len() - 3]);
    let r = run(&h, "mipi", "", Some(&col2));
    assert_eq!(r[1].title, summary, "{:?}", r);
    // 打っても読む
    let typed: String = bits.chars().flat_map(|c| [c, c, ' ']).collect();
    let r = run(&h, "mipi", &typed, None);
    assert_eq!(r[1].title, summary, "{:?}", r);
    assert_eq!(r[1].subtitle, "2 rows per bit · SSC + 32 bits · parity OK");
    // そろっていないものは今までどおり誤り
    let r = run(&h, "mipi", "1100 0011", None);
    assert!(r.iter().any(|x| x.title == "The SSC must be 10"), "{:?}", r);
}

#[test]
fn mipiの設定のコマンド() {
    let h = mipi_host();
    let r = run(&h, "mipi", "6 mw 40 F0 05", None);
    assert_eq!(r[0].title, "Masked Write is not set up");
    assert!(r[0].bad);
    let mut options = Options::new();
    options.entry("mipi".into()).or_default().insert("masked_write".into(), "0001 0101".into());
    h.set_options(options);
    assert_eq!(run(&h, "mipi", "6 ", None)[7].fill.as_deref(), Some("mipi 6 mw "));
    let r = run(&h, "mipi", "6 mw 40 F0 05", None);
    assert_eq!(band(&r), "SSC:10 | SA:0110 CMD:00010101 P:0 | ADDRESS:01000000 P:0 | MASK:11110000 P:1 | DATA:00000101 P:1 | B:0");
    assert_eq!(copies(&r[0])[3], ("Copy mask  0xF0", "0xF0"));
    let back = run(&h, "mipi", &r[0].copy, None);
    assert_eq!(titles(&back), vec!["Masked Write · SA 0x6 · Addr 0x40 · Mask 0xF0 · Data 0x05"]);
    assert_eq!(copies(&back[1])[4], ("Copy mask  0xF0", "0xF0"));
}

fn frame_rows(byte: u8) -> Vec<u8> {
    // SA 6, Register Write, 0x1C, データ
    let mut bits = String::from("0110010111001");
    bits += &format!("{:08b}", byte);
    bits.push(if byte.count_ones() % 2 == 0 { '1' } else { '0' });
    bits.chars().map(|c| c as u8 - b'0').collect()
}

#[test]
fn mipiの表を読む() {
    let h = mipi_host();
    let a = frame_rows(0x38);
    let b = frame_rows(0x80);
    let mut t = String::from("Label\tSCLK\tACTIVE\tLOW_POW\tEmpty\n");
    for d in [1, 1, 0, 0] {
        t += &format!("x\t0\t{}\t{}\t0\n", d, d);
    }
    for i in 0..a.len() {
        t += &format!("x\t1\t{}\t{}\t0\n", a[i], b[i]);
        t += &format!("x\t0\t{}\t{}\t0\n", a[i], b[i]);
    }
    for _ in 0..2 {
        t += "x\t0\t0\t0\t0\n";
    }
    let rows = run(&h, "mipi", "", Some(&t));
    assert_eq!(rows.len(), 3, "{:?}", rows);
    assert_eq!(rows[0].title, "ACTIVE");
    let summary = "Register Write · SA 0x6 · Addr 0x1C · Data 0x38";
    assert_eq!(rows[0].subtitle, format!("{summary} · parity OK"));
    assert_eq!(rows[0].copy, "1001100101110010011100000");
    assert_eq!(copies(&rows[0]), vec![
        ("Copy bits  1001100101110010011100000", "1001100101110010011100000"),
        ("Copy  Register Write · SA 0x6 · Addr 0x1C · Data 0x38", summary),
    ]);
    assert_eq!(rows[1].title, "LOW_POW");
    assert_eq!(rows[1].subtitle, "Register Write · SA 0x6 · Addr 0x1C · Data 0x80 · parity OK");
    assert_eq!(rows[2].title, "Empty");
    assert_eq!(rows[2].subtitle, "No command");
    // 見出しだけ大文字小文字が違っても読む. SSCがない列, ビットが足りない列
    let t2 = "sclk\tA\tB\n0\t1\t0\n1\t1\t0\n0\t1\t0\n1\t1\t0\n";
    let rows = run(&h, "mipi", "", Some(t2));
    assert!(rows[0].subtitle.contains("SSC not found"), "{:?}", rows);
    assert_eq!(rows[1].subtitle, "No command");
    let t3 = "SCLK\tA\n0\t1\n0\t0\n1\t0\n0\t0\n1\t1\n0\t1\n";
    let rows = run(&h, "mipi", "", Some(t3));
    assert!(rows[0].subtitle.contains("more bits for the command frame"), "{:?}", rows);
    // 表でないクリップボードは使い方
    let rows = run(&h, "mipi", "", Some("hello"));
    assert_eq!(rows[0].title, "SA CMD …");
}

#[test]
fn 例外はエラーの行() {
    let d = tmpdir("throw");
    fs::write(d.join("a.js"), r#"export const meta={title:"Bad",keyword:"bad"};
export function search(q,c){ if(q==="arr") return "str"; if(q==="ok") return [{title:"t"}]; throw new Error("boom\nsecond"); }"#).unwrap();
    let h = ExtHost::start(vec![d], None);
    let r = run(&h, "bad", "x", None);
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].title, "Bad: boom");
    let r = run(&h, "bad", "arr", None);
    assert!(r[0].title.starts_with("Bad: "), "{}", r[0].title);
    let r = run(&h, "bad", "ok", None);
    assert_eq!(r[0], ExtRow {
        id: "".into(), actions: vec![], title: "t".into(), subtitle: "".into(), copy: "t".into(), copy_explicit: false, style: RowStyle::default(), url: None, fill: None,
        complete: None, band: vec![], bad: false, copies: vec![], hint: None, guide: vec![],
        process_snapshot: Default::default(),
    });
    assert!(run(&h, "none", "x", None).is_empty());
}

#[test]
fn 検索は先頭の200行まで() {
    let d = tmpdir("many");
    fs::write(d.join("m.js"), r#"export const meta={keyword:"m"};
export function search(q){ return Array.from({length:220},(_, i)=>({title:"r"+i, url:"https://example.com/"+i})); }"#).unwrap();
    let h = ExtHost::start(vec![d], None);
    let r = run(&h, "m", "", None);
    assert_eq!(r.len(), 200);
    assert_eq!(r[1].url.as_deref(), Some("https://example.com/1"));
}

#[test]
fn 行ごとのコピー項目とキーの説明と入力案内を読む() {
    let d = tmpdir("row-guide");
    fs::write(d.join("g.js"), r#"
export const meta = { keyword: "g" };
export function search() {
  return [
    {
      title: "Frame", copy: "default", hint: "Copy frame",
      copies: [
        { label: "", copy: "invalid" }, { label: "Invalid", copy: "" },
        ...Array.from({ length: 17 }, (_, i) => ({ label: `Copy ${i}`, copy: `${i}` })),
      ],
      guide: [
        { text: "er", state: "" }, { text: "SA", state: "done" },
        { text: "[BC]", state: "now" }, { text: "ADDR", state: "other" },
        ...Array.from({ length: 13 }, (_, i) => ({ text: `DATA${i}` })),
      ],
    },
    { title: "Empty hint", hint: "" },
  ];
}
"#).unwrap();
    let h = ExtHost::start(vec![d], None);
    let rows = run(&h, "g", "", None);
    let r = &rows[0];
    assert_eq!(r.copy, "default");
    assert_eq!(r.copies, (0..16).map(|i| ExtCopy { label: format!("Copy {i}"), text: i.to_string() }).collect::<Vec<_>>());
    assert_eq!(r.hint.as_deref(), Some("Copy frame"));
    assert_eq!(r.guide.len(), 16);
    assert_eq!(r.guide[..4], [("er", ""), ("SA", "done"), ("[BC]", "now"), ("ADDR", "")]
        .map(|(text, state)| GuidePart { text: text.into(), state: state.into() }));
    assert_eq!(r.guide[15], GuidePart { text: "DATA11".into(), state: "".into() });
    assert_eq!(rows[1].hint, None);
}

#[test]
fn 無限ループは止まって次が動く() {
    let d = tmpdir("loop");
    fs::write(d.join("l.js"), r#"export const meta={title:"Loop",keyword:"l"};
export function search(q){ if(q==="loop"){ while(true){} } return [{title:"fine "+q}]; }"#).unwrap();
    let h = ExtHost::start(vec![d], None);
    let t = Instant::now();
    let r = run(&h, "l", "loop", None);
    let el = t.elapsed();
    assert_eq!(r[0].title, "Loop: 時間切れ(200ms)");
    assert!(el >= Duration::from_millis(150) && el < Duration::from_millis(1000), "{:?}", el);
    let r = run(&h, "l", "next", None);
    assert_eq!(r[0].title, "fine next");
}

#[test]
fn メモリの使いすぎも止まる() {
    let d = tmpdir("mem");
    fs::write(d.join("m.js"), r#"export const meta={title:"Mem",keyword:"m"};
export function search(q){ if(q==="big"){ const a=[]; for(;;) a.push("x".repeat(1000000)+a.length); } return [{title:"ok"}]; }"#).unwrap();
    let h = ExtHost::start(vec![d], None);
    let r = run(&h, "m", "big", None);
    assert!(r[0].title.starts_with("Mem: "), "{}", r[0].title);
    let r = run(&h, "m", "x", None);
    assert_eq!(r[0].title, "ok");
}

#[test]
fn metaのないファイルなどはエラー() {
    let d = tmpdir("nometa");
    fs::write(d.join("nometa.js"), "export function search(q){return []}").unwrap();
    fs::write(d.join("nosearch.js"), "export const meta={keyword:'a'};").unwrap();
    fs::write(d.join("syntax.js"), "export const meta = {").unwrap();
    fs::write(d.join("nokw.js"), "export const meta={}; export function search(){return []}").unwrap();
    fs::write(d.join("spin.js"), "export const meta={keyword:'s'}; while(true){}").unwrap();
    fs::write(d.join("good.js"), "export const meta={api:1,keyword:'g'}; export function search(){return []}").unwrap();
    let h = ExtHost::start(vec![d], None);
    let errs = h.errors();
    let names: Vec<&str> = errs.iter().map(|e| e.0.as_str()).collect();
    assert_eq!(names, vec!["nokw", "nometa", "nosearch", "spin", "syntax"], "{:?}", errs);
    assert!(errs[1].1.contains("meta"), "{:?}", errs);
    assert!(errs[3].1.contains("時間切れ"), "{:?}", errs);
    assert_eq!(h.list().len(), 1);
}

#[test]
fn settings_classifies_extensions_and_keeps_the_load_diagnostic() {
    use crate::presentation::ExtensionStatus;

    let dir = tmpdir("settings-status");
    fs::write(dir.join("tasks.js"), r#"export const meta = {
        api: 1, keyword: "tasks", net: ["https://example.test/"],
        settings: [{ key: "token", required: true, secret: true }],
    };
    export function search() { return []; }"#).unwrap();
    fs::write(dir.join("broken.js"), "// previous\nexport const meta = ;\n// next").unwrap();
    let host = ExtHost::start(vec![dir.clone()], None);
    let files = host.files();
    let [broken, tasks] = files.as_slice() else { panic!("expected both files") };
    let empty = SettingValues::new();
    let secrets = SettingValues::from([("token".into(), "configured".into())]);
    for (file, enabled, needs_permission, secrets, expected) in [
        (tasks, true, false, &secrets, "OK"),
        (tasks, true, false, &empty, "Needs setup"),
        (tasks, true, true, &empty, "Not allowed"),
        (broken, true, false, &empty, "Error"),
        (tasks, false, true, &empty, "Off"),
        (broken, false, false, &empty, "Off"),
    ] {
        assert_eq!(ExtensionStatus::for_settings(file.meta.as_deref(), enabled, needs_permission, &empty, secrets).label(), expected);
    }
    let error = broken.load_error.as_deref().unwrap();
    assert!(error.starts_with("broken.js:2:") && error.contains("  SyntaxError:"), "{error}");
    assert!(error.contains("1 | // previous\n  2 | export const meta = ;\n  3 | // next"), "{error}");
    drop(host);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn reloadで変更が反映される() {
    let d = tmpdir("reload");
    let p = d.join("r.js");
    fs::write(&p, r#"export const meta={title:"R",keyword:"r"}; export function search(q){return [{title:"v1"}]}"#).unwrap();
    let h = ExtHost::start(vec![d.clone()], None);
    assert_eq!(run(&h, "r", "", None)[0].title, "v1");
    // 変えていなければ読み直さない(ここでは動作だけ確かめる)
    h.reload_wait();
    assert_eq!(run(&h, "r", "", None)[0].title, "v1");
    // 内容(長さ)を変える
    fs::write(&p, r#"export const meta={title:"R2",keyword:"r2"}; export function search(q){return [{title:"version two"}]}"#).unwrap();
    h.reload_wait();
    assert_eq!(h.list()[0].keyword, "r2");
    assert_eq!(run(&h, "r2", "", None)[0].title, "version two");
    assert!(run(&h, "r", "", None).is_empty());
    // 新しいファイル, 壊す, 消す
    fs::write(d.join("n.js"), "export const meta={api:1,keyword:'n'}; export function search(){return [{title:'new'}]}").unwrap();
    h.reload_wait();
    assert_eq!(h.list().len(), 2);
    fs::write(&p, "export const meta = {").unwrap();
    h.reload_wait();
    assert_eq!(h.list().len(), 1);
    assert_eq!(h.errors().len(), 1);
    fs::remove_file(&p).unwrap();
    h.reload_wait();
    assert!(h.errors().is_empty());
    assert_eq!(h.list().len(), 1);
}

#[test]
fn クリップボードはmetaで頼んだときだけ渡る() {
    let d = tmpdir("clip");
    fs::write(d.join("a.js"), "export const meta={keyword:'a',clipboard:true}; export function search(q,c){return [{title:'['+c.clipboard+']'}]}").unwrap();
    fs::write(d.join("b.js"), "export const meta={keyword:'b'}; export function search(q,c){return [{title:'['+c.clipboard+']'}]}").unwrap();
    let h = ExtHost::start(vec![d], None);
    assert_eq!(run(&h, "a", "", Some("abc"))[0].title, "[abc]");
    assert_eq!(run(&h, "a", "", None)[0].title, "[]");
    assert_eq!(run(&h, "b", "", Some("abc"))[0].title, "[]");
}

#[test]
fn 溜まった古い要求は捨てて最新だけ実行する() {
    let d = tmpdir("gen");
    fs::write(d.join("s.js"), "export const meta={keyword:'s'}; export function search(q){ const t=Date.now(); while(Date.now()-t<60){} return [{title:q}]}").unwrap();
    let h = ExtHost::start(vec![d], None);
    let rxs: Vec<_> = (1..=10u64).map(|g| (g, h.search("s", &format!("q{}", g), None, 1000 + g))).collect();
    let mut got = Vec::new();
    for (g, rx) in rxs {
        if let Ok(r) = rx.recv() {
            assert_eq!(r.generation, 1000 + g);
            got.push(r.rows[0].title.clone());
        }
    }
    assert_eq!(got.last().unwrap(), "q10");
    assert!(got.len() < 10, "{:?}", got);
}

#[test]
fn コマンドフレームのパリティはsaを含む() {
    let h = mipi_host();
    // SAの1の数が偶数(6)と奇数(7)で, コマンドフレームのPが変わる
    for (sa, p) in [("6", "1"), ("7", "0")] {
        let r = run(&h, "mipi", &format!("{sa} w 1C 38"), None);
        assert_eq!(r[0].band[4].bits, p);
        assert!(run(&h, "mipi", &r[0].copy, None).iter().all(|x| !x.bad));
    }
}

#[test]
fn 同じファイル名は先のフォルダーを使う() {
    let a = tmpdir("prio-a");
    let b = tmpdir("prio-b");
    let missing = b.join("none");
    fs::write(a.join("x.js"), r#"export const meta={keyword:"x"};
export function search(){ return [{title:"user"}]; }"#).unwrap();
    fs::write(b.join("x.js"), r#"export const meta={keyword:"x"};
export function search(){ return [{title:"bundled"}]; }"#).unwrap();
    fs::write(b.join("y.js"), r#"export const meta={keyword:"y"};
export function search(){ return [{title:"only-b"}]; }"#).unwrap();
    // 先のフォルダーが優先. 存在しないフォルダーがあっても動く
    let h = ExtHost::start(vec![missing.clone(), a.clone(), b.clone()], None);
    assert_eq!(h.list().len(), 2);
    assert_eq!(run(&h, "x", "", None)[0].title, "user");
    assert_eq!(run(&h, "y", "", None)[0].title, "only-b");
    // 順番を逆にすると同梱の方
    let h = ExtHost::start(vec![b, a], None);
    assert_eq!(run(&h, "x", "", None)[0].title, "bundled");
}

#[test]
fn 計算のモードで使えるかはmetaで決まる() {
    let d = tmpdir("calcmeta");
    fs::write(d.join("a.js"), "export const meta={keyword:'a',calc:true}; export function search(){return []}").unwrap();
    fs::write(d.join("b.js"), "export const meta={keyword:'b'}; export function search(){return []}").unwrap();
    fs::write(d.join("mipi.js"), include_str!("../../../extensions/mipi.js")).unwrap();
    let h = ExtHost::start(vec![d], None);
    let v: Vec<(String, bool)> = h.list().into_iter().map(|m| (m.keyword, m.calc)).collect();
    assert_eq!(v, vec![("a".into(), true), ("b".into(), false), ("mipi".into(), true)]);
}

#[test]
fn itemsは既定の欄と文脈を読み使えない件だけを飛ばす() {
    let d = tmpdir("items-fields");
    fs::write(d.join("notes.js"), r#"
        export const meta = { keyword: "notes" };
        export function items(ctx) {
            if ("clipboard" in ctx || ctx.raw !== "" || ctx.options.prefix !== "Doc") throw "bad context";
            return [
                { title: ctx.options.prefix },
                { title: "" },
                null,
                { title: "Bad words", words: ["valid", 2] },
                { title: "Bad kind", kind: "other" },
                { get title() { throw "unreadable"; } },
                { title: "Wrong id", id: 42 },
                { id: "minutes", title: "議事録", subtitle: "Team notes", words: ["minutes"], kind: "url",
                  value: "https://example.com/minutes", extra: 1n }
            ];
        }
    "#).unwrap();
    let h = ExtHost::start(vec![d], None);
    h.set_options([("notes".into(), [("prefix".into(), "Doc".into())].into())].into());
    let result = h.items("notes", Some("private".into())).recv().unwrap();
    assert_eq!(result.rows.unwrap(), [
        ExtItem { id: "".into(), title: "Doc".into(), subtitle: "".into(), words: vec![],
            kind: ItemKind::Text, kind_explicit: false, style: RowStyle::default(), value: "Doc".into(), actions: vec![], process_snapshot: Default::default() },
        ExtItem { id: "minutes".into(), title: "議事録".into(), subtitle: "Team notes".into(),
            words: vec!["minutes".into()], kind: ItemKind::Url, kind_explicit: true, style: RowStyle::default(), value: "https://example.com/minutes".into(), actions: vec![], process_snapshot: Default::default() },
    ]);
    let numbers: Vec<_> = result.skipped.iter().map(|(n, _)| *n).collect();
    assert_eq!(numbers, [2, 3, 4, 5, 6]);
    assert_eq!(result.skipped[4].1, "unreadable");
    let meta = &h.list()[0];
    assert_eq!(meta.refresh_secs, 1800);
    assert!(!meta.refresh_after_action);
}

#[test]
fn itemsとsearchがあればitemsを使い更新間隔に下限がある() {
    let d = tmpdir("items-mode");
    fs::write(d.join("mixed.js"), r#"
        export const meta = { keyword: "dual", clipboard: true, refresh: 1, refresh_after_action: true };
        let calls = 0;
        export function items(ctx) { return [{title: ctx.clipboard + " " + ++calls}]; }
        export function search() { throw "search ran"; }
    "#).unwrap();
    fs::write(d.join("slow.js"), r#"
        export const meta = { keyword: "slow", refresh: 99 };
        export function items() { return []; }
    "#).unwrap();
    let h = ExtHost::start(vec![d], None);
    let metas = h.list();
    let meta = &metas[0];
    assert!(meta.items && meta.ignores_search);
    assert_eq!(meta.refresh_secs, 10);
    assert!(meta.refresh_after_action);
    assert_eq!(metas[1].refresh_secs, 99);
    assert!(run(&h, "dual", "query", None).is_empty());
    for call in 1..=2 {
        let result = h.items("mixed", Some("Clip".into())).recv().unwrap();
        assert_eq!(result.rows.unwrap()[0].title, format!("Clip {call}"));
    }
}

#[test]
fn itemsは使える先頭5000件を返す() {
    let d = tmpdir("items-limit");
    fs::write(d.join("many.js"), r#"
        export const meta = { keyword: "many" };
        export function items() {
            return [null, ...Array.from({length: 5010}, (_, i) => ({title: "Entry " + i}))];
        }
    "#).unwrap();
    let h = ExtHost::start(vec![d], None);
    let result = h.items("many", None).recv().unwrap();
    let rows = result.rows.unwrap();
    assert_eq!(rows.len(), 5000);
    assert_eq!(rows.first().unwrap().title, "Entry 0");
    assert_eq!(rows.last().unwrap().title, "Entry 4999");
}

#[test]
fn itemsの無限ループは時間切れになり次は読める() {
    let d = tmpdir("items-timeout");
    fs::write(d.join("spin.js"), r#"
        export const meta = { keyword: "spin" };
        let first = true;
        export function items() {
            if (first) { first = false; while (true) {} }
            return [{title: "Ready"}];
        }
    "#).unwrap();
    let h = ExtHost::start(vec![d], None);
    let result = h.items("spin", None).recv_timeout(Duration::from_secs(6)).unwrap();
    assert_eq!(result.rows.unwrap_err(), "時間切れ(3000ms)");
    assert!(result.elapsed >= Duration::from_millis(2800));
    assert_eq!(h.items("spin", None).recv().unwrap().rows.unwrap()[0].title, "Ready");
}

fn ext_host(tag: &str, source: &str, http: Option<Arc<dyn Http>>) -> ExtHost {
    let dir = tmpdir(tag);
    fs::write(dir.join("test.js"), source).unwrap();
    ExtHost::start(vec![dir], http)
}

#[test]
fn enter_runs_search_action_only_without_an_explicit_copy_url_or_fill() {
    let h = ext_host("enter-action", r#"
export const meta = { keyword: "tasks" };
const actions = [{title: "Complete", run: "complete"}, {title: "Send", run: "send"}];
export function complete(row) { return row.value; }
export function send() { return "Sent"; }
export function search() { return [
    {title: "Task", actions},
    {title: "Copy explicitly", copy: "", actions},
    {title: "Open", url: "https://example.com/", actions},
    {title: "Fill", fill: "query", actions},
    {title: "Copy by default"}
]; }
"#, None);
    let rows = run(&h, "tasks", "", None);
    assert_eq!(rows.iter().map(presentation::enter_runs_action).collect::<Vec<_>>(), [true, false, false, false, false]);
    assert_eq!(rows[4].copy, "Copy by default");
    let outcome = h.run_action("test", 0, &rows[0]).recv().unwrap().result.unwrap();
    assert_eq!(outcome.message, "Task");
}

#[test]
fn transport_url_preserves_query_and_selects_the_loopback_port() {
    let url = RequestUrl::parse("http://127.0.0.1:18765/memo?name=note#fragment").unwrap();
    assert_eq!((url.secure, url.host.as_str(), url.port, url.target.as_str()),
               (false, "127.0.0.1", 18765, "/memo?name=note"));
    let url = RequestUrl::parse("http://localhost?key=value").unwrap();
    assert_eq!((url.port, url.target.as_str()), (80, "/?key=value"));
    let url = RequestUrl::parse("https://example.com/").unwrap();
    assert_eq!((url.secure, url.port), (true, 443));
    assert!(RequestUrl::parse("http://example.com/").is_none());
}

#[derive(Default)]
struct FakeHttp {
    calls: Mutex<Vec<(HttpRequest, Duration)>>,
    called: Condvar,
    delays: BTreeMap<&'static str, Duration>,
    cancelled: Option<Sender<String>>,
}

impl FakeHttp {
    fn wait_for(&self, url: &str) {
        let calls = self.calls.lock().unwrap();
        let (calls, _) = self.called.wait_timeout_while(calls, Duration::from_secs(1), |calls| {
            !calls.iter().any(|(req, _)| req.url == url)
        }).unwrap();
        assert!(calls.iter().any(|(req, _)| req.url == url), "request did not start: {url}");
    }
}

impl Http for FakeHttp {
    fn send(&self, req: &HttpRequest, timeout: Duration, cancel: &CancelToken) -> Result<HttpResponse, String> {
        if let Some(cancelled) = self.cancelled.clone() {
            let url = req.url.clone();
            cancel.on_cancel(Box::new(move || { let _ = cancelled.send(url); }));
        }
        self.calls.lock().unwrap().push((HttpRequest {
            method: req.method.clone(), url: req.url.clone(),
            headers: req.headers.clone(), body: req.body.clone(),
        }, timeout));
        self.called.notify_all();
        if let Some(delay) = self.delays.get(req.url.as_str()) {
            std::thread::sleep(*delay);
        }
        if req.url.ends_with("/large") {
            return Ok(HttpResponse { status: 200, body: vec![b'a'; 4 * 1024 * 1024 + 1] });
        }
        if req.url.contains("/fail?") {
            return Err(format!(
                "Could not send {} {} {}", req.url,
                req.headers.get("Authorization").map_or("", String::as_str),
                req.body.as_deref().unwrap_or_default(),
            ));
        }
        Ok(HttpResponse { status: 404, body: vec![b'o', b'k', 0xff] })
    }
}

#[test]
fn 設定と送り先の宣言を読み誤った項目だけを飛ばす() {
    let dir = tmpdir("declarations");
    for (name, meta) in [
        ("a", r#"{api:1, keyword:"a", settings:[
            {key:"workspace_2", label:"Workspace", required:true, placeholder:"42"},
            {key:"mode", choices:["Fast","Safe"]},
            {key:"token", secret:true, required:true},
            {key:"wrong-key"}, {key:"mixed", secret:true, choices:[]},
            {key:"日本語"}, {key:""}
          ], net:["https://example.com/api/","http://127.0.0.1:1234/","http://localhost/",
                  "http://example.com/","http://localhost.example.com/"]}"#),
        ("b", r#"{api:1, keyword:"b", net:["file:///somewhere"]}"#),
        ("c", r#"{api:1, keyword:"c", wait_ms:-2}"#),
        ("d", r#"{api:1, keyword:"d", wait_ms:5000}"#),
        ("e", r#"{api:1, keyword:"e", wait_ms:725}"#),
    ] {
        fs::write(dir.join(format!("{name}.js")), format!(
            "export const meta={meta}; export function search(){{return []}}"
        )).unwrap();
    }
    let h = ExtHost::start(vec![dir], None);
    let metas = h.list();
    assert_eq!(metas[0].settings, [
        SettingSpec { key: "workspace_2".into(), label: "Workspace".into(), required: true,
            placeholder: Some("42".into()), kind: SettingKind::Text },
        SettingSpec { key: "mode".into(), label: "mode".into(), required: false,
            placeholder: None, kind: SettingKind::Choice(vec!["Fast".into(), "Safe".into()]) },
        SettingSpec { key: "token".into(), label: "token".into(), required: true,
            placeholder: None, kind: SettingKind::Secret },
    ]);
    assert_eq!(metas[0].net, ["https://example.com/api/", "http://127.0.0.1:1234/", "http://localhost/"]);
    assert!(metas[1].net.is_empty());
    assert_eq!(metas.iter().map(|m| m.wait_ms).collect::<Vec<_>>(), [100, 0, 0, 2000, 725]);
    assert!(h.errors().is_empty());
    assert_eq!(load_warnings(&h), [
        ("a".into(), "settings: bad key \"wrong-key\"".into()),
        ("a".into(), "settings: \"mixed\" cannot be both secret and choices".into()),
        ("a".into(), "settings: bad key \"日本語\"".into()),
        ("a".into(), "settings: bad key \"\"".into()),
        ("a".into(), "net: \"http://example.com/\" must start with https://".into()),
        ("a".into(), "net: \"http://localhost.example.com/\" must start with https://".into()),
        ("b".into(), "net: \"file:///somewhere\" must start with https://".into()),
    ]);
}

#[test]
fn 設定を重ねて渡し空の必須項目を宣言順に探す() {
    let h = ext_host("settings", r#"
        export const meta = { keyword: "test", settings: [
          {key: "mode"}, {key: "site", required: true}, {key: "token", required: true, secret: true},
        ] };
        export function search(q, ctx) {
          if (ctx.options.token !== undefined || ctx.settings.other !== undefined) throw Error("wrong extension");
          return [{ title: ctx.options.site + " / " + ctx.settings.site + " / " + ctx.settings.mode,
            subtitle: ctx.settings.token === "secret token" ? "token set" : "token absent" }];
        }
    "#, None);
    let meta = &h.list()[0];
    let mut options = SettingValues::from([("mode".into(), "fast".into())]);
    let mut secrets = SettingValues::from([("token".into(), "".into())]);
    assert_eq!(missing_setting(meta, &options, &secrets).unwrap().key, "site");
    options.insert("site".into(), "config".into());
    assert_eq!(missing_setting(meta, &options, &secrets).unwrap().key, "token");
    secrets.insert("token".into(), "secret token".into());
    secrets.insert("site".into(), "".into());
    assert_eq!(missing_setting(meta, &options, &secrets).unwrap().key, "site");
    secrets.insert("site".into(), "override".into());
    assert_eq!(missing_setting(meta, &options, &secrets), None);
    h.set_options([("test".into(), options)].into());
    h.set_secrets([("test".into(), secrets), ("other".into(), [("other".into(), "other".into())].into())].into());
    let rows = run(&h, "test", "", None);
    assert_eq!(rows[0].title, "config / override / fast");
    assert_eq!(rows[0].subtitle, "token set");
}

#[test]
fn httpの送り先とメソッドを制限し応答とログを返す() {
    let fake = Arc::new(FakeHttp::default());
    let h = ext_host("http-search", r#"
        export const meta = { keyword:"test", net:["https://example.com/api/", "http://localhost"] };
        export function search(q, ctx) {
          const url = q === "outside" ? "https://example.com/outside?private=query" :
                      q === "loopback" ? "http://localhost:80@example.com/path" :
                      "https://example.com/api/tasks?private=query";
          try {
            const response = ctx.http({url, method: q === "post" ? "POST" : undefined});
            return [{ title: response.status + " " + response.text }];
          } catch (error) {
            return [{ title: error instanceof Error ? error.message : "not an Error" }];
          }
        }
    "#, Some(fake.clone()));
    for (query, message) in [
        ("outside", "not in meta.net: https://example.com/outside"),
        ("loopback", "not in meta.net: http://localhost:80@example.com/path"),
        ("post", "only GET is allowed here (POST/PUT/DELETE only in actions)"),
    ] {
        let result = h.search("test", query, None, next_gen()).recv().unwrap();
        assert_eq!(result.rows[0].title, message);
        assert!(result.http.is_empty());
    }
    let result = h.search("test", "get", None, next_gen()).recv().unwrap();
    assert_eq!(result.rows[0].title, "404 ok�");
    assert_eq!(result.http.len(), 1);
    assert_eq!(result.http[0].method, "GET");
    assert_eq!(result.http[0].url_without_query, "https://example.com/api/tasks");
    assert_eq!(result.http[0].status_or_error, Ok(404));
    let calls = fake.calls.lock().unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0.url, "https://example.com/api/tasks?private=query");
    assert!(calls[0].1 > Duration::from_secs(2) && calls[0].1 <= Duration::from_secs(3));
}

#[test]
fn meta_netはホスト境界を越えて照合しない() {
    let fake = Arc::new(FakeHttp::default());
    let h = ext_host("host-boundary", r#"
        export const meta = { keyword:"test", net:["https://example.com"] };
        export function search(q, ctx) {
          return [{title: ctx.http({url:q}).status + ""}];
        }
    "#, Some(fake.clone()));
    assert_eq!(run(&h, "test", "https://example.com.other.test/path", None)[0].title,
        "test: not in meta.net: https://example.com.other.test/path");
    assert_eq!(run(&h, "test", "https://example.com/api/x", None)[0].title, "404");
    assert_eq!(fake.calls.lock().unwrap().len(), 1);
}

#[test]
fn 通信クライアントがなければhttpを使えない() {
    let h = ext_host("no-transport", r#"
        export const meta = { keyword:"test", net:["https://example.com/"] };
        export function search(q, ctx) { ctx.http({url:"https://example.com/"}); }
    "#, None);
    assert_eq!(run(&h, "test", "", None)[0].title, "test: http is not available");
}

#[test]
fn 一覧と操作で通信し行の無効な操作だけを落とす() {
    let fake = Arc::new(FakeHttp::default());
    let h = ext_host("row-actions", r#"
        export const meta = { keyword:"test", net:["https://example.com/api/"] };
        export function items(ctx) {
          const response = ctx.http({ url: "https://example.com/api/tasks" });
          return [{ id: "42", title: "Task", subtitle: ctx.settings.mode + " " + response.status,
            kind: "url", value: "https://example.com/task/42",
            actions: [{ title: "Invalid", run: "missing" }, { title: "Complete task", run: "complete" }] }];
        }
        export function complete(row, ctx) {
          if (row.kind !== "url" || row.value !== "https://example.com/task/42" || row.subtitle !== "fast 404")
            throw Error("wrong row");
          ctx.http({ method: "PUT", url: "https://example.com/api/tasks/" + row.id + "?complete=true",
            headers: {Authorization: ctx.settings.token}, body: JSON.stringify({completed: true}) });
          return { message: "Completed: " + row.title, refresh: true, close: true };
        }
    "#, Some(fake.clone()));
    h.set_options([("test".into(), [("mode".into(), "fast".into())].into())].into());
    h.set_secrets([("test".into(), [("token".into(), "secret token".into())].into())].into());
    let list = h.items("test", None).recv().unwrap();
    assert_eq!(list.http[0].method, "GET");
    assert_eq!(list.skipped.len(), 1);
    assert_eq!(list.skipped[0].0, 1);
    assert!(list.skipped[0].1.contains("missing"));
    let rows = list.rows.unwrap();
    assert_eq!(rows[0].actions, [ExtAction { title: "Complete task".into(), run: "complete".into(), confirm: None }]);
    let done = h.run_action("test", 0, &rows[0]).recv().unwrap();
    assert_eq!(done.result.unwrap(), ActionOutcome {
        message: "Completed: Task".into(), refresh: true, close: true, ..Default::default()
    });
    assert_eq!(done.http[0].url_without_query, "https://example.com/api/tasks/42");
    let calls = fake.calls.lock().unwrap();
    let (put, timeout) = &calls[1];
    assert_eq!(put.method, "PUT");
    assert_eq!(put.headers["Authorization"], "secret token");
    assert_eq!(put.body.as_deref(), Some(r#"{"completed":true}"#));
    assert!(*timeout > Duration::from_secs(9) && *timeout <= Duration::from_secs(10));
}

#[test]
fn 検索の行を操作に渡し戻り値と例外を受け取る() {
    let h = ext_host("search-actions", r#"
        export const meta = { keyword: "test" };
        function privateAction() {}
        export const notFunction = "text";
        export function search(q, ctx) {
          return [{ id:q, title:"Title", subtitle:"Subtitle", copy:"Value", actions: [
            {title:"Invalid",run:"privateAction"}, {title:"Also invalid",run:"notFunction"}, {title:"Run", run:"act"},
          ] }];
        }
        export function act(row, ctx) {
          if (Object.keys(row).sort().join(",") !== "id,kind,subtitle,title,value" ||
              row.kind !== "text" || row.value !== "Value" || row.title !== "Title" || row.subtitle !== "Subtitle")
            throw Error("wrong row");
          if (row.id === "null") return null;
          if (row.id === "text") return "Message";
          if (row.id === "throw") throw new Error("First line\nSecond line");
        }
    "#, None);
    for (id, expected) in [
        ("undefined", Ok(ActionOutcome::default())),
        ("null", Ok(ActionOutcome::default())),
        ("text", Ok(ActionOutcome { message: "Message".into(), ..ActionOutcome::default() })),
        ("throw", Err("First line\nSecond line".into())),
    ] {
        let rows = run(&h, "test", id, None);
        assert_eq!(rows[0].actions, [ExtAction { title: "Run".into(), run: "act".into(), confirm: None }]);
        assert_eq!(h.run_action("test", 0, &rows[0]).recv().unwrap().result, expected);
    }
}

#[test]
fn 通信は呼び出しごとに20件までで以前のctxは再利用できない() {
    let fake = Arc::new(FakeHttp::default());
    let h = ext_host("http-count", r#"
        export const meta = { keyword:"test", net:["https://example.com/api/"] };
        let old;
        export function search(q, ctx) {
          const url = "https://example.com/api/tasks";
          if (q === "old") { old.http({url}); }
          old = ctx;
          const count = Number(q);
          for (let i = 0; i < count; i++) ctx.http({url});
          return [{title:"Sent " + count}];
        }
    "#, Some(fake.clone()));
    let result = h.search("test", "21", None, next_gen()).recv().unwrap();
    assert_eq!(result.rows[0].title, "test: too many requests");
    assert_eq!(result.http.len(), 20);
    assert_eq!(run(&h, "test", "old", None)[0].title, "test: http is not available");
    let next = h.search("test", "1", None, next_gen()).recv().unwrap();
    assert_eq!(next.rows[0].title, "Sent 1");
    assert_eq!(next.http.len(), 1);
    let calls = fake.calls.lock().unwrap();
    assert_eq!(calls.len(), 21);
    assert!(calls[19].1 < calls[0].1);
}

#[test]
fn 詳しい内容は文字だけで4000文字まで返す() {
    let fake = Arc::new(FakeHttp::default());
    let h = ext_host("detail", r#"
        export const meta = { keyword:"test", net:["https://example.com/api/"] };
        export function search(q, ctx) { return [{id:q, title:"Row", copy:"Value"}]; }
        export function detail(row, ctx) {
          if (row.id === "invalid") return {text:"object"};
          if (row.id === "empty") return "";
          if (row.id === "long") return "詳".repeat(4000) + "X";
          if (row.id === "post") ctx.http({ method: "POST", url: "https://example.com/api/" });
          const res = ctx.http({ url: "https://example.com/api/" });
          return row.value + " / " + ctx.settings.mode + " / " + res.status;
        }
    "#, Some(fake));
    h.set_options([("test".into(), [("mode".into(), "fast".into())].into())].into());
    assert!(h.list()[0].detail);
    for (id, expected) in [
        ("plain", Ok("Value / fast / 404".into())),
        ("empty", Ok(String::new())),
        ("long", Ok("詳".repeat(4000))),
        ("invalid", Err("detail must return text".into())),
        ("post", Err("only GET is allowed here (POST/PUT/DELETE only in actions)".into())),
    ] {
        let rows = run(&h, "test", id, None);
        let detail = h.detail("test", &rows[0]).recv().unwrap();
        assert_eq!(detail.result, expected);
        assert_eq!(detail.http.len(), usize::from(id == "plain"));
    }
}

#[test]
fn 検索の制限時間は通信の可否で変わり送受信の間も進む() {
    let fake = Arc::new(FakeHttp {
        delays: [("https://example.com/api/slow", Duration::from_secs(5))].into(),
        ..FakeHttp::default()
    });
    let h = ext_host("slow-http", r#"
        export const meta = { keyword:"test", net:["https://example.com/api/"] };
        export function search(q, ctx) {
          if (q === "slow") ctx.http({url:"https://example.com/api/slow"});
          return [{title:"Ready"}];
        }
    "#, Some(fake));
    let result = h.search("test", "slow", None, next_gen()).recv_timeout(Duration::from_millis(3300)).unwrap();
    assert_eq!(result.rows[0].title, "test: 時間切れ(3000ms)");
    assert_eq!(result.http[0].status_or_error, Err("timeout".into()));
    assert!(result.http[0].elapsed >= Duration::from_millis(2800));
    assert_eq!(run(&h, "test", "ready", None)[0].title, "Ready");
}

#[test]
fn 大きすぎる応答を断りエラーとログから通信の機密を除く() {
    let fake = Arc::new(FakeHttp::default());
    let h = ext_host("http-errors", r#"
        export const meta = { keyword:"test", net:["https://example.com/api/"] };
        export function search(q, ctx) {
          if (q === "fail" || q === "raw") {
            const url = "https://example.com/api/fail?test=query-secret";
            try {
              ctx.http({url, headers: {Authorization:"Bearer " + ctx.settings.token}, body:"private request body"});
            } catch (error) {
              if (q === "fail") throw error;
              const expected = "Could not send " + url + " Bearer " + ctx.settings.token + " private request body";
              return [{ title: error instanceof Error && error.message === expected ? "same error" : "different error" }];
            }
          }
          if (q === "echo") {
            const response = ctx.http({url:"https://example.com/api/"});
            throw Error("Server said: " + response.text);
          }
          ctx.http({url:"https://example.com/api/large"});
        }
    "#, Some(fake));
    h.set_secrets([("test".into(), [("token".into(), "secret token".into())].into())].into());
    let fail = h.search("test", "fail", None, next_gen()).recv().unwrap();
    assert_eq!(fail.rows[0].title, "test: Could not send https://example.com/api/fail [redacted] [redacted]");
    assert_eq!(fail.http[0].status_or_error, Err("Could not send https://example.com/api/fail [redacted] [redacted]".into()));
    assert_eq!(run(&h, "test", "raw", None)[0].title, "same error");
    assert_eq!(run(&h, "test", "echo", None)[0].title, "test: Server said: [redacted]");
    assert_eq!(run(&h, "test", "large", None)[0].title, "test: response too large");
}

fn action_row(id: &str) -> ActionRow {
    ActionRow {
        id: id.into(), title: "Row".into(), subtitle: String::new(), value: String::new(),
        kind: ItemKind::Text, actions: vec![ExtAction { title: "Run".into(), run: "act".into(), confirm: None }],
        process_snapshot: Default::default(),
    }
}

#[test]
fn permission_gate_blocks_search_items_detail_and_actions() {
    let dir = tmpdir("permission-gate");
    let source = r#"
        export const meta = { api: 1, keyword: "test", net: ["https://example.com/api/"] };
        export function search(q, ctx) {
            ctx.http({url:"https://example.com/api/search"});
            return [{title: "Found"}];
        }
        export function detail(row, ctx) {
            ctx.http({url:"https://example.com/api/detail"});
            return "Details";
        }
        export function act(row, ctx) {
            ctx.http({url:"https://example.com/api/action"});
            return "Done";
        }
    "#;
    fs::write(dir.join("test.js"), source).unwrap();
    fs::write(dir.join("items.js"), r#"
        export const meta = { api: 1, keyword: "items", net: ["https://example.com/api/"] };
        export function items(ctx) {
            ctx.http({url:"https://example.com/api/items"});
            return [{title: "Listed"}];
        }
    "#).unwrap();
    let fake = Arc::new(FakeHttp::default());
    let allowed = Arc::new(AtomicBool::new(false));
    let policy = allowed.clone();
    let host = ExtHost::start_with_access(vec![dir.clone()], Some(fake.clone()), move |meta, _, _| {
        if policy.load(Ordering::Acquire) {
            Access::Allowed
        } else {
            Access::NeedsPermission(PermissionChanges { first: true, new_net: meta.net.clone(), ..Default::default() })
        }
    });
    let search = host.list().into_iter().find(|meta| meta.name == "test").unwrap();
    let row = action_row("row");
    assert!(host.search_extension(&search, "x", None, next_gen()).recv().unwrap().failed);
    assert!(host.items("items", None).recv().unwrap().rows.is_err());
    assert!(host.detail("test", row.clone()).recv().unwrap().result.is_err());
    assert!(host.run_action("test", 0, row.clone()).recv().unwrap().result.is_err());
    assert!(fake.calls.lock().unwrap().is_empty());

    allowed.store(true, Ordering::Release);
    assert_eq!(host.search_extension(&search, "x", None, next_gen()).recv().unwrap().rows[0].title, "Found");
    assert_eq!(host.items("items", None).recv().unwrap().rows.unwrap()[0].title, "Listed");
    assert_eq!(host.detail("test", row.clone()).recv().unwrap().result.unwrap(), "Details");
    assert_eq!(host.run_action("test", 0, row.clone()).recv().unwrap().result.unwrap().message, "Done");
    assert_eq!(fake.calls.lock().unwrap().len(), 4);

    drop(host);
    fs::remove_dir_all(dir).unwrap();
}

fn host_with_other_search(tag: &str, source: &str, http: Arc<FakeHttp>) -> ExtHost {
    let dir = tmpdir(tag);
    fs::write(dir.join("a.js"), source).unwrap();
    fs::write(dir.join("b.js"), r#"
        export const meta = { keyword: "b", calc: true, calcBits: 16 };
        export function search(q) { return [{title:q}]; }
    "#).unwrap();
    ExtHost::start(vec![dir], Some(http))
}

#[test]
fn 操作の実行中も別の拡張は検索できる() {
    let fake = Arc::new(FakeHttp::default());
    let h = host_with_other_search("lane-action", r#"
        export const meta = { keyword:"a", net:["https://example.com/api/"] };
        export function search() { return []; }
        export function act(row, ctx) {
          ctx.http({url:"https://example.com/api/action"});
          const until = Date.now() + 2000;
          while (Date.now() < until) {}
          return "Done";
        }
    "#, fake.clone());
    let action = h.run_action("a", 0, action_row(""));
    fake.wait_for("https://example.com/api/action");
    let result = h.search("b", "Ready", None, next_gen()).recv_timeout(Duration::from_millis(200)).unwrap();
    assert_eq!(result.rows[0].title, "Ready");
    assert!(matches!(action.try_recv(), Err(TryRecvError::Empty)));
    assert_eq!(action.recv().unwrap().result.unwrap().message, "Done");
}

#[test]
fn itemsの読み直し中も別の拡張は検索できる() {
    let fake = Arc::new(FakeHttp::default());
    let h = host_with_other_search("lane-items", r#"
        export const meta = { keyword:"a", net:["https://example.com/api/"] };
        let calls = 0;
        export function items(ctx) {
          if (++calls === 2) {
            ctx.http({url:"https://example.com/api/refresh"});
            const until = Date.now() + 1500;
            while (Date.now() < until) {}
          }
          return [{title:"Call " + calls}];
        }
    "#, fake.clone());
    assert_eq!(h.items("a", None).recv().unwrap().rows.unwrap()[0].title, "Call 1");
    let refresh = h.items("a", None);
    fake.wait_for("https://example.com/api/refresh");
    let result = h.search("b", "Ready", None, next_gen()).recv_timeout(Duration::from_millis(200)).unwrap();
    assert_eq!(result.rows[0].title, "Ready");
    assert!(matches!(refresh.try_recv(), Err(TryRecvError::Empty)));
    assert_eq!(refresh.recv().unwrap().rows.unwrap()[0].title, "Call 2");
}

#[test]
fn 詳細の通信中も同じ拡張を検索でき新しい詳細で打ち切れる() {
    let fake = Arc::new(FakeHttp {
        delays: [("https://example.com/api/detail", Duration::from_secs(2))].into(),
        ..FakeHttp::default()
    });
    let h = ext_host("lane-detail", r#"
        export const meta = { keyword:"test", net:["https://example.com/api/"] };
        let calls = 0;
        export function search() { return [{title:"Search " + ++calls}]; }
        export function detail(row, ctx) {
          const call = ++calls;
          if (row.id === "slow") ctx.http({url:"https://example.com/api/detail"});
          return "Detail " + call;
        }
    "#, Some(fake.clone()));
    let detail = h.detail("test", action_row("slow"));
    fake.wait_for("https://example.com/api/detail");
    let search = h.search("test", "", None, next_gen()).recv_timeout(Duration::from_millis(200)).unwrap();
    assert_eq!(search.rows[0].title, "Search 1");
    assert!(matches!(detail.try_recv(), Err(TryRecvError::Empty)));

    let next = h.detail("test", action_row("fast")).recv_timeout(Duration::from_millis(200)).unwrap();
    assert_eq!(next.result.unwrap(), "Detail 2");
    let cancelled = detail.recv().unwrap();
    assert!(cancelled.cancelled);
    assert_eq!(cancelled.http[0].status_or_error, Err("cancelled".into()));
    assert_eq!(run(&h, "test", "", None)[0].title, "Search 2");
}

pub(super) const LATEST_SEARCH_EXT: &str = "lane-latest";
pub(super) static LATEST_SEARCH_GATE: Mutex<()> = Mutex::new(());

#[test]
fn 検索の通信を打ち切り待機中の古い検索を捨てる() {
    let (notify, cancelled) = channel();
    let fake = Arc::new(FakeHttp {
        delays: [
            ("https://example.com/api/first", Duration::from_secs(2)),
            ("https://example.com/api/middle", Duration::from_secs(2)),
        ].into(),
        cancelled: Some(notify),
        ..FakeHttp::default()
    });
    let dir = tmpdir(LATEST_SEARCH_EXT);
    fs::write(dir.join(format!("{LATEST_SEARCH_EXT}.js")), r#"
        export const meta = { keyword:"test", net:["https://example.com/api/"] };
        export function search(q, ctx) {
          if (q !== "last") ctx.http({url:"https://example.com/api/" + q});
          return [{title:q}];
        }
    "#).unwrap();
    let h = ExtHost::start(vec![dir], Some(fake.clone()));
    let (first, middle, last) = {
        // 最初の検索のあと, 残り2件を送るまでレーンを待たせる.
        let _gate = LATEST_SEARCH_GATE.lock().unwrap();
        let first = h.search("test", "first", None, next_gen());
        fake.wait_for("https://example.com/api/first");
        let middle = h.search("test", "middle", None, next_gen());
        let last = h.search("test", "last", None, next_gen());
        (first, middle, last)
    };
    let result = last.recv_timeout(Duration::from_millis(500)).unwrap();
    assert_eq!(result.rows[0].title, "last");
    let first = first.recv().unwrap();
    assert!(first.cancelled && first.rows.is_empty());
    assert_eq!(first.http[0].status_or_error, Err("cancelled".into()));
    assert!(middle.recv().is_err());
    assert_eq!(cancelled.recv_timeout(Duration::from_millis(200)).unwrap(), "https://example.com/api/first");
    assert_eq!(fake.calls.lock().unwrap().len(), 1);
}

#[test]
fn 検索の無限ループを次の検索で打ち切れる() {
    let fake = Arc::new(FakeHttp::default());
    let h = ext_host("lane-spin", r#"
        export const meta = { keyword:"test", net:["https://example.com/api/"] };
        export function search(q, ctx) {
          if (q === "spin") {
            ctx.http({url:"https://example.com/api/started"});
            while (true) {}
          }
          return [{title:q}];
        }
    "#, Some(fake.clone()));
    let spinning = h.search("test", "spin", None, next_gen());
    fake.wait_for("https://example.com/api/started");
    std::thread::sleep(Duration::from_millis(30));
    let ready = h.search("test", "Ready", None, next_gen()).recv_timeout(Duration::from_millis(200)).unwrap();
    assert_eq!(ready.rows[0].title, "Ready");
    let spinning = spinning.recv().unwrap();
    assert!(spinning.cancelled && spinning.rows.is_empty());
    assert_eq!(spinning.http[0].status_or_error, Ok(404));
}

#[test]
fn 同じ計算入力の検索を拡張ごとに実行する() {
    let fake = Arc::new(FakeHttp {
        delays: [("https://example.com/api/calc", Duration::from_millis(500))].into(),
        ..FakeHttp::default()
    });
    let h = host_with_other_search("lane-calc", r#"
        export const meta = { keyword:"a", calc:true, calcBits:16, net:["https://example.com/api/"] };
        export function search(q, ctx) {
          ctx.http({url:"https://example.com/api/calc"});
          return [{title:q}];
        }
    "#, fake.clone());
    let generation = next_gen();
    let input = "1110111100000000";
    let a = h.search("a", input, None, generation);
    fake.wait_for("https://example.com/api/calc");
    let b = h.search("b", input, None, generation).recv_timeout(Duration::from_millis(200)).unwrap();
    assert_eq!(b.rows[0].title, input);
    assert!(matches!(a.try_recv(), Err(TryRecvError::Empty)));
    assert_eq!(a.recv().unwrap().rows[0].title, input);
}

#[test]
fn ファイルの変更で動いているレーンを閉じ削除後は呼べない() {
    let fake = Arc::new(FakeHttp {
        delays: [
            ("https://example.com/api/search", Duration::from_secs(2)),
            ("https://example.com/api/detail", Duration::from_secs(2)),
            ("https://example.com/api/action", Duration::from_secs(2)),
        ].into(),
        ..FakeHttp::default()
    });
    let dir = tmpdir("lane-reload");
    let file = dir.join("a.js");
    fs::write(&file, r#"
        export const meta = { keyword:"a", net:["https://example.com/api/"] };
        export function search(q, ctx) { ctx.http({url:"https://example.com/api/search"}); return []; }
        export function detail(row, ctx) { ctx.http({url:"https://example.com/api/detail"}); return "old"; }
        export function act(row, ctx) { ctx.http({url:"https://example.com/api/action"}); return "old"; }
    "#).unwrap();
    let h = ExtHost::start(vec![dir], Some(fake.clone()));
    let search = h.search("a", "", None, next_gen());
    let detail = h.detail("a", action_row(""));
    let action = h.run_action("a", 0, action_row(""));
    for url in ["https://example.com/api/search", "https://example.com/api/detail", "https://example.com/api/action"] {
        fake.wait_for(url);
    }

    fs::write(&file, r#"
        export const meta = { keyword:"a" };
        export function search() { return [{title:"new search"}]; }
        export function detail() { return "new detail"; }
        export function act() { return "new action"; }
    "#).unwrap();
    h.reload_async().recv_timeout(Duration::from_millis(500)).unwrap();
    assert!(search.recv().unwrap().cancelled);
    assert!(detail.recv().unwrap().cancelled);
    let action = action.recv().unwrap();
    assert_eq!(action.result, Err("cancelled".into()));
    assert_eq!(action.http[0].status_or_error, Err("cancelled".into()));
    assert_eq!(run(&h, "a", "", None)[0].title, "new search");
    assert_eq!(h.detail("a", action_row("")).recv().unwrap().result.unwrap(), "new detail");
    assert_eq!(h.run_action("a", 0, action_row("")).recv().unwrap().result.unwrap().message, "new action");

    fs::remove_file(&file).unwrap();
    h.reload_wait();
    assert!(run(&h, "a", "", None).is_empty());
    assert!(h.detail("a", action_row("")).recv().unwrap().result.is_err());
    assert!(h.run_action("a", 0, action_row("")).recv().unwrap().result.is_err());
}

#[test]
fn 書き換え中に送った検索は読み直し後の新しい内容で実行する() {
    let dir = tmpdir("lane-reload-search");
    let file = dir.join("a.js");
    fs::write(&file, r#"
        export const meta = { keyword:"a" };
        export function search() { return [{title:"old"}]; }
    "#).unwrap();
    let h = ExtHost::start(vec![dir], None);
    assert_eq!(run(&h, "a", "", None)[0].title, "old");

    fs::write(&file, r#"
        export const meta = { keyword:"a" };
        export function search() { return [{title:"newer"}]; }
    "#).unwrap();
    let reload = h.reload_async();
    assert!(reload.recv_timeout(Duration::from_secs(1)).unwrap());
    assert!(!h.reload_async().recv_timeout(Duration::from_secs(1)).unwrap());
    let result = h.search("a", "", None, next_gen()).recv_timeout(Duration::from_secs(1)).unwrap();
    assert_eq!(result.rows[0].title, "newer");
}

#[test]
fn 一覧と操作は順に実行されモジュールの変数を共有する() {
    let h = ext_host("lane-job", r#"
        export const meta = { keyword:"test" };
        let count = 0;
        export function items() { return [{title:"Items " + ++count}]; }
        export function act() { return "Action " + ++count; }
        export function detail() { return "Detail " + ++count; }
    "#, None);
    let first = h.items("test", None);
    let action = h.run_action("test", 0, action_row(""));
    let last = h.items("test", None);
    assert_eq!(first.recv().unwrap().rows.unwrap()[0].title, "Items 1");
    assert_eq!(action.recv().unwrap().result.unwrap().message, "Action 2");
    assert_eq!(last.recv().unwrap().rows.unwrap()[0].title, "Items 3");
    assert_eq!(h.detail("test", action_row("")).recv().unwrap().result.unwrap(), "Detail 1");
}

#[test]
fn ホストを落とすと通信中のジョブを打ち切って戻る() {
    let fake = Arc::new(FakeHttp {
        delays: [("https://example.com/api/action", Duration::from_secs(2))].into(),
        ..FakeHttp::default()
    });
    let h = ext_host("lane-drop", r#"
        export const meta = { keyword:"test", net:["https://example.com/api/"] };
        export function search() { return []; }
        export function act(row, ctx) {
          ctx.http({url:"https://example.com/api/action"});
          return "Done";
        }
    "#, Some(fake.clone()));
    let active = h.run_action("test", 0, action_row(""));
    fake.wait_for("https://example.com/api/action");
    let queued = h.run_action("test", 0, action_row(""));
    let start = Instant::now();
    drop(h);
    assert!(start.elapsed() < Duration::from_millis(500));
    assert_eq!(active.recv().unwrap().result, Err("cancelled".into()));
    assert!(queued.recv().is_err());
}

fn trial_source(tag: &str, source: &str) -> PathBuf {
    let path = tmpdir(tag).join("trial.js");
    fs::write(&path, source).unwrap();
    path
}

#[test]
fn windows_are_absent_and_arrange_fails_without_the_declaration() {
    let path = trial_source("windows-no-permission", r#"
export const meta = { api: 1, keyword: "win", examples: [{ input: "", action: "place" }] };
export function search(_, ctx) {
  if ("windows" in ctx || "displays" in ctx) throw Error("Unexpected access to windows");
  return [{ title: "No window access", actions: [{ title: "Place", run: "place" }] }];
}
export function place() { return { arrange: [] }; }
"#);
    let report = test_extension(&path, &TestOptions::default());
    assert_eq!(report.examples[0].rows[0].title, "No window access");
    assert!(report.to_string().contains(r#"Add "windows" to meta.uses."#), "{report}");
}

#[test]
fn arrange_validates_fields_and_accepts_at_most_one_hundred_entries() {
    let path = trial_source("arrange-validation", r#"
const valid = { exe: "C:\\Apps\\editor.exe", x: -600, y: 300, w: 600, h: 400 };
const cases = {
  ok: Array(100).fill(valid), limit: Array(101).fill(valid), object: valid, hole: [,],
  missingExe: [{ ...valid, exe: undefined }], relativeExe: [{ ...valid, exe: "editor.exe" }],
  missingY: [{ ...valid, y: undefined }], fractionalX: [{ ...valid, x: 0.5 }],
  wrongWidth: [{ ...valid, w: "600" }], zeroHeight: [{ ...valid, h: 0 }],
  wrongDocument: [{ ...valid, document: 1 }], wrongState: [{ ...valid, state: true }],
  wrongOpen: [{ ...valid, open: 1 }],
};
export const meta = { api: 1, keyword: "win", uses: ["windows"],
  examples: Object.keys(cases).map(input => ({ input, action: "place" })) };
export function search(input) {
  return [{ title: input, actions: [{ title: "Place", run: "place" }] }];
}
export function place(row) { return { arrange: cases[row.title] }; }
"#);
    let report = test_extension(&path, &TestOptions::default());
    assert!(report.examples[0].ok, "{report}");
    assert_eq!(report.examples[0].notes, ["arrange 100 windows"]);
    for (example, field) in report.examples[1..].iter().zip([
        "at most 100", "must be an array", "arrange[0]", "exe", "exe", ".y", ".x", ".w", ".h",
        "document", "state", "open",
    ]) {
        let error = example.error.as_ref().unwrap_or_else(|| panic!("{} was accepted", example.input));
        assert!(error.message.contains(field), "{}: {}", example.input, error.message);
    }
}

#[test]
fn arrange_accepts_null_document_as_missing_but_rejects_other_non_strings() {
    let path = trial_source("arrange-null-document", r#"
const valid = { exe: "C:\\Apps\\editor.exe", x: 0, y: 0, w: 600, h: 400 };
export const meta = { api: 1, keyword: "win", uses: ["windows"],
  examples: ["null", "number"].map(input => ({ input, action: "place" })) };
export function search(input) { return [{ title: input, actions: [{ title: "Place", run: "place" }] }]; }
export function place(row) { return { arrange: [{ ...valid, document: row.title === "null" ? null : 42 }] }; }
"#);
    let report = test_extension(&path, &TestOptions::default());
    assert!(report.examples[0].ok, "{report}");
    assert!(report.examples[1].error.as_ref().unwrap().message.contains("document"), "{report}");
}

#[test]
fn offline_window_fixtures_produce_arrange_and_data_notes_without_saving() {
    let path = trial_source("arrange-fixtures", r#"
const exe = "C:\\Apps\\editor.exe";
const win = { id: 1, exe, title: "Draft", x: 10, y: 20, w: 200, h: 200,
  state: "min", display: 1, document: null };
const screen = { id: 1, x: 0, y: 0, w: 1200, h: 600,
  work: { x: 0, y: 0, w: 1200, h: 550 }, scale: 1.25, primary: true };
export const meta = { api: 1, keyword: "win", uses: ["windows"],
  examples: [{ input: "", windows: [win], displays: [screen],
    expect: ["Draft · 550 · 1.25 · null"], action: "place" }] };
export function search(_, ctx) {
  const [w] = ctx.windows();
  const [d] = ctx.displays();
  return [{ title: [w.title, d.work.h, d.scale, JSON.stringify(ctx.data())].join(" · "),
    actions: [{ title: "Place", run: "place" }] }];
}
export function place(_, ctx) {
  const [w] = ctx.windows();
  return { data: "é", arrange: [w, w, w].map(({ document, ...bounds }) => bounds) };
}
"#);
    let report = test_extension(&path, &TestOptions::default());
    assert!(report.ok, "{report}");
    assert!(report.to_string().contains("  data saved (4 bytes)\n  arrange 3 windows\n"), "{report}");
    assert!(!path.parent().unwrap().join("extensions/data/trial.json").exists());
}

struct DataServices(PathBuf);

impl Services for DataServices {
    fn clipboard_history(&self, _: usize) -> Vec<ClipboardEntry> { Vec::new() }
    fn calendar_events(&self, _: CalendarRange) -> Vec<CalendarEvent> { Vec::new() }
    fn calendar_status(&self) -> CalendarStatus { CalendarStatus::default() }
    fn processes(&self) -> Vec<Process> { Vec::new() }
    fn local_now(&self) -> i64 { 0 }
    fn run(&self, _: &RunCommand, _: Instant, _: &AtomicBool) -> Result<RunResult, RunError> {
        Err(RunError::Failed("run is not available".into()))
    }
    fn extension_data_root(&self) -> Option<PathBuf> { Some(self.0.clone()) }
}

#[test]
fn action_data_replaces_its_own_json_and_preserves_it_when_the_limit_is_exceeded() {
    let path = trial_source("action-data", r#"
export const meta = { api: 1, keyword: "data", title: "Stored data", uses: ["windows"] };
export function search(input, ctx) {
  const data = ctx.data();
  const title = typeof data === "string" ? String(data.length) : JSON.stringify(data);
  return [{ title, copy: input, actions: [{ title: "Save", run: "save" }] }];
}
export function save(row) {
  if (row.value === "initial") return { data: { items: [1, false] }, arrange: [] };
  if (row.value === "invalid") return { data: null, arrange: [{}] };
  if (row.value === "clear") return { data: null };
  const len = (1024 * 1024 - 2) / 2;
  return { data: "é".repeat(len + Number(row.value === "tooLarge")) };
}
"#);
    let root = path.parent().unwrap().to_owned();
    fs::write(root.join("other.js"), r#"
export const meta = { api: 1, keyword: "other" };
export function search(_, ctx) {
  return [{ title: JSON.stringify(ctx.data()), actions: [{ title: "Save", run: "save" }] }];
}
export function save() { return { data: 42 }; }
"#).unwrap();
    let host = ExtHost::start(vec![root.clone()], None).with_services(Arc::new(DataServices(root.clone())));
    let file = root.join("extensions/data/trial.json");
    let action = |input| {
        let row = run(&host, "data", input, None).remove(0);
        host.run_action("trial", 0, &row).recv().unwrap().result
    };
    assert_eq!(run(&host, "data", "", None)[0].title, "null");
    let result = action("initial").unwrap();
    assert!(matches!(result.effect, Some(ActionEffect::Arrange(Arrangement { name, .. })) if name == "Stored data"));
    assert_eq!(fs::read_to_string(&file).unwrap(), r#"{"items":[1,false]}"#);
    assert!(action("invalid").is_err());
    assert_eq!(run(&host, "data", "", None)[0].title, r#"{"items":[1,false]}"#);
    let other = run(&host, "other", "", None).remove(0);
    assert_eq!(other.title, "null");
    host.run_action("other", 0, &other).recv().unwrap().result.unwrap();
    assert_eq!(run(&host, "other", "", None)[0].title, "42");
    assert_eq!(fs::read_to_string(&file).unwrap(), r#"{"items":[1,false]}"#);

    action("limit").unwrap();
    let limit = fs::read(&file).unwrap();
    assert_eq!(limit.len(), 1024 * 1024);
    assert_eq!(run(&host, "data", "", None)[0].title, "524287");
    assert!(action("tooLarge").unwrap_err().contains("1 MiB"));
    assert_eq!(fs::read(&file).unwrap(), limit);

    action("clear").unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "null");
    assert_eq!(run(&host, "data", "", None)[0].title, "null");
}

#[test]
fn extension_loads_services_and_programs_alongside_examples() {
    let path = trial_source("services-run", r#"
        export const meta = {
            api: 1, keyword: "tools", examples: ["check"],
            uses: ["chatgpt", "kill", "contacts", "other", "calendar", "kill"],
            run: {
                find: { program: "where.exe", args: ["/Q", "{name}"], typing: true },
                info_2: { program: "%LOCALAPPDATA%\\Tools\\Info.exe" },
                "bad name": { program: "ignored.exe" },
                missing: { program: "" },
                bad_args: { program: "ignored.exe", args: ["a", 2] },
                bad_array: { program: "ignored.exe", args: "a" },
            }
        };
        export function search(query) { return [{title: query}]; }
    "#);
    let host = ExtHost::start(vec![path.parent().unwrap().to_owned()], None);
    let [meta] = host.list().try_into().unwrap();
    assert_eq!(meta.uses, ["chatgpt", "kill", "calendar"]);
    assert_eq!(meta.permission_uses().map(String::as_str).collect::<Vec<_>>(), ["kill", "calendar"]);
    assert_eq!(meta.run, [
        RunSpec { name: "find".into(), program: "where.exe".into(),
            args: vec!["/Q".into(), "{name}".into()], typing: true },
        RunSpec { name: "info_2".into(), program: r"%LOCALAPPDATA%\Tools\Info.exe".into(),
            args: vec![], typing: false },
    ]);
    assert_eq!(meta.run.iter().map(RunSpec::grant_key).collect::<Vec<_>>(), [
        "find=where.exe /Q {name} [typing]", r"info_2=%LOCALAPPDATA%\Tools\Info.exe",
    ]);
    let report = test_extension(&path, &TestOptions::default());
    assert!(report.ok, "{report}");
    assert_eq!(report.to_string().lines().next(), Some("trial.js: OK (api 1, keyword tools, search, uses chatgpt+kill+calendar, run 2)"));
    assert_eq!(report.warnings, [
        r#"uses: "contacts" is not available yet"#, r#"uses: unknown "other""#,
        r#"run: bad name "bad name""#, "run.bad_args: args must be strings",
        "run.bad_array: args must be strings", "run.missing: program is missing",
    ]);
}

#[test]
fn chatgpt_alone_does_not_require_permission_and_bad_declaration_types_warn() {
    let dir = tmpdir("uses-types");
    for (name, declarations) in [
        ("chatgpt", r#"uses: ["chatgpt"]"#),
        ("invalid", r#"uses: "kill", run: []"#),
        ("mixed", r#"uses: [true, "calendar", null]"#),
    ] {
        fs::write(dir.join(format!("{name}.js")), format!(
            "export const meta={{api: 1, keyword: '{name}', {declarations}}}; export function search(){{return [];}}"
        )).unwrap();
    }
    let host = ExtHost::start(vec![dir], None);
    let [chatgpt, invalid, mixed] = host.list().try_into().unwrap();
    assert!(!chatgpt.declares_permissions());
    assert!(!invalid.declares_permissions());
    assert!(mixed.declares_permissions());
    assert_eq!(mixed.uses, ["calendar"]);
    assert_eq!(load_warnings(&host), [
        ("invalid".into(), "uses must be an array of strings".into()),
        ("invalid".into(), "run must be an object".into()),
        ("mixed".into(), "uses must be an array of strings".into()),
    ]);
}

#[test]
fn general_purpose_programs_fail_the_load_and_ext_test() {
    let path = trial_source("run-blocked", "");
    for (program, filename) in [
        ("cmd", "cmd"), ("PoWeRsHeLl.ExE", "PoWeRsHeLl.ExE"),
        (r"C:\Windows\System32\wscript.COM", "wscript.COM"), ("C:/tools/Node.exe", "Node.exe"),
        (r"%LOCALAPPDATA%\tools\custom.BAT", "custom.BAT"),
    ] {
        let program = serde_json::json!(program);
        fs::write(&path, format!(
            "export const meta={{api: 1, keyword: 'run', run: {{find: {{program: {program}}}}}}}; export function search(){{return [];}}"
        )).unwrap();
        let host = ExtHost::start(vec![path.parent().unwrap().to_owned()], None);
        let reason = format!("{filename} can run any command. Use a script in the scripts folder instead.");
        assert!(host.list().is_empty());
        assert_eq!(host.errors(), [("trial".into(), reason.clone())]);
        let report = test_extension(&path, &TestOptions::default());
        assert!(!report.ok);
        assert_eq!(report.errors[0].message, reason);
        assert_eq!(report.errors[0].hint.as_deref(),
            Some("Move this command to a script in the scripts folder (it is asked before it runs)."));
    }
}

#[test]
fn permission_preview_describes_services_command_templates_and_changed_permissions() {
    use crate::presentation::permission_lines;
    let host = ext_host("service-permission-lines", r#"
        export const meta = {
            api: 1, keyword: "tools", uses: ["clipboard-history", "calendar", "chatgpt", "processes", "kill"],
            run: {
                find: { program: "where.exe", args: ["{name}"], typing: true },
                info: { program: "info.exe", args: ["{not-valid}", "{file_2}"] }
            }
        };
        export function search() { return []; }
    "#, None);
    let [mut meta] = host.list().try_into().unwrap();
    let changes = PermissionChanges {
        new_uses: vec!["calendar".into()], new_run: vec!["find=where.exe {name} [typing]".into()],
        ..Default::default()
    };
    let lines = permission_lines(&meta, &changes);
    assert_eq!(lines.iter().map(|line| (line.text.as_str(), line.code.as_str(), line.suffix.as_str(), line.new))
        .collect::<Vec<_>>(), [
            ("Reads your clipboard history (text and file paths, not images)", "", "", false),
            ("Reads your Outlook calendar", "", "", true),
            ("Reads the list of running programs", "", "", false),
            ("Can end programs (asks you each time)", "", "", false),
            ("Runs ", "where.exe {name}", " · runs while you type", true),
            ("Runs ", "info.exe {not-valid} {file_2}", "", false),
            ("", "", "{…} is filled by the extension. Each value is passed as one argument.", false),
            ("", "", "Can't read files.", false),
        ]);
    let first = PermissionChanges { first: true, ..changes };
    assert!(permission_lines(&meta, &first).iter().all(|line| !line.new));
    meta.uses.clear();
    meta.run.remove(0);
    meta.run[0].args.pop();
    let lines = permission_lines(&meta, &first);
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[1].suffix, "Can't read files or the clipboard.");
    meta.run.clear();
    let lines = permission_lines(&meta, &first);
    assert_eq!(lines[0].suffix, "Can't read files or the clipboard, or run programs.");
    meta.clipboard = true;
    let lines = permission_lines(&meta, &first);
    assert_eq!(lines[1].suffix, "Can't read files or run programs.");
}

#[test]
fn file_permission_lines_mark_only_the_changed_location() {
    use crate::presentation::permission_lines;
    use hikidashi_core::ext_permissions::Grants;

    let mut meta = inspect_source("parts.js", r#"
export const meta = {api: 1, keyword: "pn", files: {
  parts: {kind: "file", label: "Parts table", path: "C:\\parts.csv"},
  docs: {kind: "folder", label: "Drawings", path: "\\\\server\\share\\docs"},
  picked: {kind: "file", label: "Price list"},
  output: {kind: "folder", label: "Inventory"},
}};
export function items() { return []; }
"#).unwrap();
    let mut grants = Grants::default();
    let Access::NeedsPermission(first) = meta.permission_access(&grants) else { panic!("file access should require permission") };
    let lines = permission_lines(&meta, &first);
    assert_eq!(lines.iter().map(|line| (format!("{}{}{}", line.text, line.code, line.suffix), line.code.as_str(), line.new))
        .collect::<Vec<_>>(), [
            (r"Reads Parts table: C:\parts.csv".into(), r"C:\parts.csv", false),
            (r"Reads files in Drawings: \\server\share\docs".into(), r"\\server\share\docs", false),
            ("Reads Price list: you choose the file next".into(), "", false),
            ("Reads files in Inventory: you choose the folder next".into(), "", false),
            ("Can't send what you type, read other files or the clipboard, or run programs.".into(), "", false),
        ]);

    let mut chosen = meta.permission_requirements();
    chosen.files.insert("picked".into(), Some(r"C:\prices.csv".into()));
    chosen.files.insert("output".into(), Some(r"C:\inventory".into()));
    grants.allow(&meta.name, chosen, "2026-12-21".into());
    assert!(matches!(meta.permission_access(&grants), Access::Allowed));

    meta.files.iter_mut().find(|spec| spec.name == "parts").unwrap().path = Some(r"D:\parts.csv".into());
    let Access::NeedsPermission(changes) = meta.permission_access(&grants) else { panic!("changed path should require permission") };
    let marked: Vec<_> = permission_lines(&meta, &changes).into_iter().filter(|line| line.new)
        .map(|line| (line.text, line.code)).collect();
    assert_eq!(marked, [("Reads Parts table: ".into(), r"D:\parts.csv".into())]);
}

#[test]
fn a_file_picker_waits_for_other_permissions_and_follows_declaration_order() {
    use hikidashi_core::ext_permissions::Grants;

    let meta = inspect_source("parts.js", r#"
export const meta = { api: 1, keyword: "pn", net: ["https://example.com/"], files: {
  source: { kind: "file" },
  archive: { kind: "folder" },
}};
export function items() { return []; }
"#).unwrap();
    let mut grants = Grants::default();
    let choice = |grants: &Grants| match meta.permission_access(grants) {
        Access::NeedsPermission(changes) => meta.next_file_choice(&changes).map(|spec| spec.name.as_str()),
        _ => None,
    };
    assert_eq!(choice(&grants), None);
    grants.allow(&meta.name, meta.permission_requirements(), "2026-12-21".into());
    assert_eq!(choice(&grants), Some("source"));
    assert!(grants.choose_file(&meta.name, "source", None, r"C:\parts.csv".into(), "2026-12-21".into()));
    assert_eq!(choice(&grants), Some("archive"));
}

#[test]
fn extension_api_and_empty_examples() {
    let path = trial_source("trial-api", r#"
export const meta = { keyword: "check" };
export function search() { throw Error("Search has no example to run"); }
"#);
    let report = test_extension(&path, &TestOptions::default());
    assert!(report.ok);
    assert_eq!(report.meta.as_ref().unwrap().api, 1);
    assert_eq!(report.warnings, ["meta.api is missing. Add api: 1 to meta."]);
    assert!(report.to_string().contains("no examples. Add meta.examples to test search results."));
    assert!(report.examples.is_empty());

    fs::write(&path, r#"export const meta = { api: 2, keyword: "check" }; export function search() {}"#).unwrap();
    let h = ExtHost::start(vec![path.parent().unwrap().to_owned()], None);
    assert!(h.list().is_empty());
    assert_eq!(h.errors(), [("trial".into(), "needs a newer Hikidashi (api 2)".into())]);
    let report = test_extension(&path, &TestOptions::default());
    assert!(!report.ok);
    assert_eq!(report.to_string(), "trial.js: FAILED\n  trial.js: needs a newer Hikidashi (api 2)\n1 error");
}

#[test]
fn extension_examples_report_text_and_json() {
    let path = trial_source("trial-report", r#"
export const meta = {
  keyword: "trial", title: "Trial", calc: true,
  settings: [{key: "mode", choices: ["Fast", "Slow"]}, {key: "name"}, {key: "key", secret: true}],
  net: ["https://host/trial/"],
  examples: ["plain", {
    input: "mock", settings: {name: "Ada", key: "mock-secret"},
    http: [
      {url: "https://host/trial/read", json: {z: 3, a: 1}},
      {url: "https://host/trial/read?q=1", body: "unexpected response"},
      {method: "PUT", url: "https://host/trial/done", status: 202, body: "Done"}
    ],
    expect: ['{"z":3,"a":1}', "Ready"], action: "complete", expectMessage: "Done 202", detail: true
  }]
};
export function search(q, ctx) {
  if (q !== "mock") {
    if (ctx.settings.name !== "test" || ctx.settings.key !== "test") throw Error("Wrong defaults");
    return [{title: q, subtitle: ctx.settings.mode}];
  }
  const url = "https://host/trial/read?q=1";
  const a = ctx.http({url});
  const b = ctx.http({url});
  if (a.text !== b.text || a.status !== 200) throw Error("Wrong response");
  return [{title: "Ready", subtitle: ctx.settings.name, actions: [{title: "Complete", run: "complete"}]},
          {title: a.text}, ...[3, 4, 5, 6].map(n => ({title: "Row " + n}))];
}
export function complete(row, ctx) {
  if (ctx.settings.key !== "mock-secret" || row.title !== "Ready") throw Error("Wrong action context");
  const reply = ctx.http({method: "PUT", url: "https://host/trial/done"});
  return {message: reply.text + " " + reply.status};
}
export function detail(row) { return row.title + "\nDetails\nThird line\nHidden fourth line"; }
"#);
    let report = test_extension(&path, &TestOptions { inputs: vec!["extra".into()], ..TestOptions::default() });
    assert!(report.ok, "{report}");
    let [plain, mock, extra] = &report.examples[..] else { panic!("{report}") };
    assert_eq!(report.to_string(), format!(r#"trial.js: OK (api 1, keyword trial, search, calc)
example 1 "plain": OK, 1 rows, {} ms
  plain · Fast
example 2 "mock": OK, 6 rows, {} ms
  Ready · Ada
  {{"z":3,"a":1}}
  Row 3
  Row 4
  Row 5
  … 1 more rows
  message: Done 202
  detail:
    Ready
    Details
    Third line
example 3 "extra": OK, 1 rows, {} ms
  extra · Fast
warning: meta.api is missing. Add api: 1 to meta.
3 examples, 0 failed"#, plain.ms, mock.ms, extra.ms));
    let json = report.to_json();
    assert_eq!(json["meta"], serde_json::json!({
        "api": 1, "keyword": "trial", "title": "Trial", "kind": "search", "net": ["https://host/trial/"],
    }));
    assert_eq!(json["examples"][1]["rows"][5], serde_json::json!({"title":"Row 6","subtitle":""}));
    assert_eq!(json["examples"][1]["message"], "Done 202");
    assert_eq!(json["examples"][1]["detail"], "Ready\nDetails\nThird line");
    assert_eq!(json["examples"][1]["ms"], mock.ms as u64);
}

#[test]
fn extension_examples_missing_reply_and_network_permission() {
    let path = trial_source("trial-http", r#"
export const meta = {api: 1, keyword: "net", net: ["https://host/path"], examples: [
  "first",
  "missing",
  {input: "denied", http: [{url: "https://other/path", body: "fake"}]},
  "caught",
  {input: "private", http: [{url: "https://host/path"}]}
]};
export function search(q, ctx) {
  if (q === "first") return [];
  if (q === "private") {
    const url = "https://host/path?payload=raw-query";
    ctx.http({url, body: "{\"body\":\"embedded-request\"}"});
    throw Error(url.split("?")[1]);
  }
  if (q === "denied") return [{title: ctx.http({url: "https://other/path?token=denied-key"}).text}];
  try {
    return [{title: ctx.http({url: "https://host/path?token=private-query",
      headers: {"X-Token": "private-header"}, body: "private-body"}).text}];
  } catch (err) {
    if (q !== "caught") throw err;
    return [];
  }
}
"#);
    let report = test_extension(&path, &TestOptions::default());
    assert!(!report.ok);
    let error = report.examples[1].error.as_ref().unwrap();
    assert_eq!(error.message, "no reply for GET https://host/path in example 2.");
    assert_eq!(error.hint.as_deref(), Some("Add it to examples[1].http."));
    assert_eq!(error.example, Some(2));
    let denied = report.examples[2].error.as_ref().unwrap();
    assert_eq!(denied.message, "not in meta.net: https://other/path");
    assert_eq!(denied.hint.as_deref(), Some("Add the URL prefix to meta.net."));
    assert!(report.examples[3].error.as_ref().unwrap().message.contains("in example 4."));
    let text = report.to_string();
    assert!(text.contains("hint: Add it to examples[1].http."));
    for private in ["private-query", "private-header", "private-body", "denied-key", "raw-query", "embedded-request"] {
        assert!(!text.contains(private));
        assert!(!report.to_json().to_string().contains(private));
    }
}

#[test]
fn extension_examples_show_compile_and_runtime_error_locations() {
    let path = trial_source("trial-location", "export const meta = {api: 1, keyword: 'where'};\nexport function search() {\n  const x = ;\n}");
    let syntax = test_extension(&path, &TestOptions::default());
    assert!(!syntax.ok);
    assert!(syntax.to_string().contains("trial.js:3:"));
    assert!(syntax.errors[0].message.starts_with("SyntaxError:"));
    assert_eq!(syntax.to_json()["errors"][0]["source"][1], serde_json::json!({"line": 3, "text": "  const x = ;"}));

    fs::write(&path, "export const meta = {api: 1, keyword: 'where', examples: ['x']};\nfunction broken() {\n  const z = undefined;\n  return z.toFixed(2);\n}\nexport function search() { return broken(); }").unwrap();
    let runtime = test_extension(&path, &TestOptions::default());
    assert!(!runtime.ok);
    let text = runtime.to_string();
    assert!(text.contains("trial.js:4:") && text.contains("TypeError:"), "{text}");
    assert!(text.contains("    3 |   const z = undefined;\n    4 |   return z.toFixed(2);"), "{text}");
    assert_eq!(runtime.to_json()["examples"][0]["error"]["line"], 4);
    assert!(runtime.examples[0].error.as_ref().unwrap().column.is_some());
}

#[test]
fn extension_examples_online_use_real_settings_and_skip_checks_and_action() {
    let transport = Arc::new(FakeHttp::default());
    let path = trial_source("trial-online", r#"
export const meta = { api: 1, keyword: "trial", net: ["https://host/path"], examples: [{
  input: "", settings: {mode: "fake", token: "fake-secret"},
  http: [{url: "https://host/path", status: 200}], expect: ["wrong"],
  action: "complete", expectMessage: "wrong"
}] };
export function search(q, ctx) {
  const reply = ctx.http({url: "https://host/path", headers: {"X-Token": ctx.settings.token}});
  return [{title: ctx.settings.mode + " " + reply.status, subtitle: ctx.settings.token,
           actions: [{title: "Complete", run: "complete"}]}];
}
export function complete(row, ctx) { ctx.http({method: "POST", url: "https://host/path"}); throw Error("Ran action"); }
"#);
    let report = test_extension(&path, &TestOptions {
        online: true, http: Some(transport.clone()),
        settings: [("mode".into(), "actual".into())].into(),
        secrets: [("token".into(), "actual-secret".into())].into(),
        ..TestOptions::default()
    });
    assert!(report.ok, "{report}");
    assert_eq!(report.examples[0].rows[0].title, "actual 404");
    let text = report.to_string();
    assert!(text.contains("  not checked online\n  skipped action \"complete\" (online)\n"));
    assert!(!text.contains("actual-secret"));
    assert!(!report.to_json().to_string().contains("actual-secret"));
    let calls = transport.calls.lock().unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0.headers["X-Token"], "actual-secret");
}

#[test]
fn extension_items_examples_use_filtered_first_row() {
    let path = trial_source("trial-items", r#"
export const meta = { api: 1, keyword: "trial", examples: ["", {
  input: "selected", expect: ["Second"], action: "show", expectMessage: "Second", detail: true
}] };
export function items() {
  return [{title: "Skipped", subtitle: 42, words: ["selected"]}, {title: "First"},
          {title: "Second", words: ["selected"], actions: [{title:"Show", run:"show"}]}];
}
export function show(row) { return row.title; }
export function detail(row) { return "Details for " + row.title; }
"#);
    let filter = |query: &str, rows: &[ExtItem]| {
        rows.iter().enumerate().filter(|(_, row)| row.words.iter().any(|word| word.text() == query))
            .map(|(index, _)| index).collect()
    };
    let report = test_extension(&path, &TestOptions { filter_items: Some(&filter), ..TestOptions::default() });
    assert!(report.ok, "{report}");
    assert_eq!(report.meta.as_ref().unwrap().kind, "items");
    assert_eq!(report.examples[0].rows.len(), 2);
    assert_eq!(report.examples[0].rows[0].title, "First");
    assert_eq!(report.examples[1].rows.len(), 1);
    assert_eq!(report.examples[1].rows[0].title, "Second");
    assert_eq!(report.examples[1].detail.as_deref(), Some("Details for Second"));
}

#[test]
fn invalid_example_shapes_and_results_fail_individually() {
    let path = trial_source("trial-shape", r#"
const circular = {}; circular.loop = circular;
export const meta = { api: 1, keyword: "trial", examples: [
  "first", {input: 2}, {input: "missing action", action: "complete"},
  {input: "both", http: [{url: "https://host", body: "", json: false}]},
  {input: "circular", http: [{url: "https://host", json: circular}]},
  {input: "wrong detail", detail: null}, "bad title", "last"
]};
export function search(q) { return [{title: q === "bad title" ? 1 : q}]; }
"#);
    let report = test_extension(&path, &TestOptions::default());
    assert!(!report.ok);
    assert!(report.errors.is_empty());
    let errors: Vec<_> = report.examples.iter().map(|ex| ex.error.as_ref().map(|err| err.message.as_str())).collect();
    assert_eq!(errors, [
        None, Some("examples[1].input must be a string"), Some(r#"no action "complete" on the first row"#),
        Some("examples[3].http[0] cannot have both body and json"),
        Some("examples[4].http[0].json must be JSON serializable"),
        Some("examples[5].detail must be a boolean"), Some("row title must be a string"), None,
    ]);
    assert_eq!(report.examples[6].error.as_ref().unwrap().hint.as_deref(),
               Some("Each row needs a title string. Convert values with String(value)."));
}

#[test]
fn extension_examples_respect_http_call_limit() {
    let path = trial_source("trial-cap", r#"
export const meta = {api: 1, keyword: "cap", net: ["https://host/"], examples: [{
  input: "21", http: [{url: "https://host/"}]
}, {
  input: "20", http: [{url: "https://host/"}]
}] };
export function search(count, ctx) {
  for (let i = 0; i < Number(count); i++) ctx.http({url: "https://host/"});
  return [];
}
"#);
    let report = test_extension(&path, &TestOptions::default());
    assert!(report.examples[0].error.as_ref().unwrap().message.contains("too many requests"));
    assert!(report.examples[1].ok, "{report}");
}

#[test]
fn extension_examples_have_hints_for_missing_exports_and_timeouts() {
    let path = trial_source("trial-hints", "");
    for (source, hint) in [
        ("export function search() {}", r#"Export const meta = { api: 1, keyword: "..." }."#),
        ("export const meta = {api: 1}; export function search() {}", "Add keyword to meta."),
        ("export const meta = {api: 1, keyword: 'trial'};", "Export search(query, ctx) or items(ctx)."),
    ] {
        fs::write(&path, source).unwrap();
        let report = test_extension(&path, &TestOptions::default());
        assert_eq!(report.errors[0].hint.as_deref(), Some(hint));
    }
    fs::write(path.as_path(), r#"
export const meta = {api: 1, keyword: "trial", examples: ["loop", "next"]};
export function search(q) { if (q === "loop") while (true) {} return []; }
"#).unwrap();
    let report = test_extension(&path, &TestOptions::default());
    assert_eq!(report.examples[0].error.as_ref().unwrap().hint.as_deref(),
               Some("Make it faster, or use items for lists you can collect in advance."));
    assert!(report.examples[1].ok, "{report}");
}

struct ReadingServices;

#[derive(Default)]
struct TestFiles {
    live: PathBuf,
    logs: Arc<Mutex<Vec<String>>>,
}

impl Services for TestFiles {
    fn extension_files(&self) -> Option<Arc<dyn FileServices>> {
        Some(Arc::new(TestFiles { live: self.live.clone(), logs: self.logs.clone() }))
    }
    fn local_now(&self) -> i64 { 0 }
    fn clipboard_history(&self, _: usize) -> Vec<ClipboardEntry> { vec![] }
    fn calendar_events(&self, _: CalendarRange) -> Vec<CalendarEvent> { vec![] }
    fn calendar_status(&self) -> CalendarStatus { CalendarStatus::default() }
    fn processes(&self) -> Vec<Process> { vec![] }
    fn run(&self, _: &RunCommand, _: Instant, _: &AtomicBool) -> Result<RunResult, RunError> {
        unreachable!()
    }
}

impl FileServices for TestFiles {
    fn location(&self, _: &str, spec: &FileSpec) -> Option<PathBuf> {
        match (spec.name.as_str(), spec.path.as_deref()) {
            ("chosen", None) | ("source", None) | (_, Some(r"C:\parts.csv")) => Some(self.live.clone()),
            (_, path) => path.map(PathBuf::from),
        }
    }

    fn read_file(&self, path: &FilePath, limit: usize) -> std::io::Result<Vec<u8>> {
        use std::io::Read;
        if path.path().file_name().is_some_and(|name| name == "slow.txt") {
            std::thread::sleep(std::time::Duration::from_millis(3200));
        }
        if path.root == std::path::Path::new(r"\\server\share\parts.csv") {
            return Err(std::io::ErrorKind::NetworkUnreachable.into());
        }
        let mut bytes = Vec::new();
        fs::File::open(path.path())?.take(limit as u64 + 1).read_to_end(&mut bytes)?;
        Ok(bytes)
    }

    fn list_dir(&self, path: &FilePath) -> std::io::Result<Box<dyn Iterator<Item = std::io::Result<FileEntry>>>> {
        Ok(Box::new(fs::read_dir(path.path())?.map(|entry| {
            let entry = entry?;
            let meta = entry.metadata()?;
            let (kind, size) = if meta.is_dir() { (FileKind::Folder, 0) } else { (FileKind::File, meta.len()) };
            Ok(FileEntry { name: entry.file_name().to_string_lossy().into_owned(), kind, size })
        })))
    }

    fn decode_cp932(&self, bytes: &[u8]) -> Result<String, String> {
        match bytes {
            [0x95, 0x69, 0x94, 0xd4] => Ok("品番".into()),
            _ => Err("unknown CP932 fixture".into()),
        }
    }

    fn log_read(&self, message: &str) {
        self.logs.lock().unwrap().push(message.into());
    }
}

#[test]
fn files_declarations_are_loaded_or_reported_as_errors() {
    let dir = tmpdir("files-declarations");
    let entries = (0..9).map(|i| format!("p{i}: {{kind: 'file'}}")).collect::<Vec<_>>().join(",");
    let cases = [
        ("type", "[]".into(), "meta.files:"),
        ("key", "{Bad: {kind:'file'}}".into(), "meta.files.Bad:"),
        ("long-key", format!("{{{}: {{kind:'file'}}}}", "a".repeat(33)), "meta.files.aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa:"),
        ("kind", "{parts: {kind:'csv'}}".into(), "meta.files.parts: kind"),
        ("label", "{parts: {kind:'file',label:7}}".into(), "meta.files.parts: label"),
        ("badpath", "{parts: {kind:'file',path:'parts.csv'}}".into(), "meta.files.parts: path"),
        ("drive-relative", "{parts: {kind:'file',path:'C:parts.csv'}}".into(), "meta.files.parts: path"),
        ("server-only", r"{parts: {kind:'file',path:'\\\\server'}}".into(), "meta.files.parts: path"),
        ("count", format!("{{{entries}}}"), "meta.files.p8:"),
    ];
    for (name, files, _) in &cases {
        fs::write(dir.join(format!("{name}.js")),
            format!("export const meta = {{api: 1, keyword: '{name}', files: {files}}}; export function items() {{ return []; }}")).unwrap();
    }
    fs::write(dir.join("valid.js"), r#"
export const meta = {api: 1, keyword: "valid", examples: [""], files: {
  "parts_1-a": {kind: "file", label: "Parts table", path: "C:\\parts.csv"},
  docs: {kind: "folder", path: "\\\\server\\share\\docs"},
  picked: {kind: "file"},
}};
export function items() { return []; }
"#).unwrap();
    let host = ExtHost::start(vec![dir], None);
    for (name, _, prefix) in cases {
        let file = host.files().into_iter().find(|file| file.name == name).unwrap();
        assert!(file.meta.is_none());
        assert!(file.load_error.as_deref().and_then(|err| err.split_once("  "))
            .is_some_and(|(_, reason)| reason.starts_with(prefix)), "{:?}", file.load_error);
    }
    assert_eq!(host.list()[0].files, [
        FileSpec { name: "parts_1-a".into(), kind: FileKind::File, label: "Parts table".into(), path: Some(r"C:\parts.csv".into()) },
        FileSpec { name: "docs".into(), kind: FileKind::Folder, label: "docs".into(), path: Some(r"\\server\share\docs".into()) },
        FileSpec { name: "picked".into(), kind: FileKind::File, label: "picked".into(), path: None },
    ]);
}

#[test]
fn files_read_fixture_encodings_and_enforce_the_byte_limit() {
    let path = trial_source("files-encoding", r#"
export const meta = {api: 1, keyword: "read", files: {
  utf8: {kind: "file"}, cp932: {kind: "file"}, limit: {kind: "file"}
}, examples: [
  {input: "", files: {utf8: "utf8.txt", cp932: "cp932.txt", limit: "at-limit.txt"},
   expect: ["部品 品番 4194304"]},
  {input: "", files: {utf8: "utf8.txt", cp932: "cp932.txt", limit: "large.txt"}},
]};
export function items(ctx) {
  return [{title: [ctx.readText("utf8"), ctx.readText("cp932", ""), ctx.readText("limit").length].join(" ")}];
}
"#);
    let dir = path.parent().unwrap();
    fs::write(dir.join("utf8.txt"), "\u{feff}部品").unwrap();
    fs::write(dir.join("cp932.txt"), [0x95, 0x69, 0x94, 0xd4]).unwrap();
    fs::write(dir.join("at-limit.txt"), vec![b'a'; 4 * 1024 * 1024]).unwrap();
    fs::write(dir.join("large.txt"), vec![b'a'; 4 * 1024 * 1024 + 1]).unwrap();
    let services = Arc::new(TestFiles::default());
    let report = test_extension(&path, &TestOptions { services: Some(services.clone()), ..Default::default() });
    assert!(report.examples[0].ok, "{report}");
    assert_eq!(report.examples[1].error.as_ref().unwrap().message, "Error: readText: large.txt is larger than 4 MB");
    let log = services.logs.lock().unwrap();
    assert_eq!(log.len(), 6);
    for (entry, prefix) in log.iter().zip(["ext: read trial.utf8 9 bytes utf-8 ", "ext: read trial.cp932 4 bytes cp932 "]) {
        assert!(entry.strip_prefix(prefix).and_then(|ms| ms.strip_suffix("ms")).is_some_and(|ms| ms.parse::<u128>().is_ok()));
    }
    assert_eq!(log.last().unwrap(), "ext: read trial.limit failed: large.txt is larger than 4 MB");
}

#[test]
fn files_validate_relative_paths_and_sort_and_limit_directory_entries() {
    let path = trial_source("files-relative", r#"
export const meta = {api: 1, keyword: "read", files: { docs: {kind: "folder"} },
  examples: [{input: "", files: {docs: "sample"}, expect: ["1000 0000 0999 folder file 3 text"]},
             {input: "", files: {docs: "../sample"}}]};
export function items(ctx) {
  for (const [relative, reason] of [
    ["nested/../00", ".."], ["..\\00", ".."], [".. /00", ".."], ["\\00", "relative"],
    ["/00", "relative"], ["C:00", "relative"], ["D:\\00", "relative"],
    ["\\\\server\\share\\00", "relative"], ["\0", "NUL"], ["x".repeat(261), "260"],
  ]) {
    let message;
    try { ctx.readText("docs", relative); } catch (e) { message = e.message; }
    if (!message?.startsWith("readText: ") || !message.includes(reason)) throw Error(String(message));
  }
  const entries = ctx.listFiles("docs", "nested\\table");
  return [{title: [entries.length, entries[0].name, entries.at(-1).name, entries[0].kind,
    entries[1].kind, entries[1].size, ctx.readText("docs", "nested/table\\0000/info.txt")].join(" ")}];
}
"#);
    let table = path.parent().unwrap().join("sample/nested/table");
    fs::create_dir_all(table.join("0000")).unwrap();
    fs::write(table.join("0000/info.txt"), "text").unwrap();
    for i in (1..=1000).rev() {
        fs::write(table.join(format!("{i:04}")), "abc").unwrap();
    }
    let report = test_extension(&path, &TestOptions { services: Some(Arc::new(TestFiles::default())), ..Default::default() });
    assert!(report.examples[0].ok, "{report}");
    assert_eq!(report.examples[1].error.as_ref().unwrap().message, "examples[1].files.docs: path must not contain ..");
}

#[test]
fn files_test_uses_fixtures_offline_and_declared_locations_online() {
    let path = trial_source("files-test-mode", r#"
export const meta = {api: 1, keyword: "mode", files: {
  parts: {kind: "file", label: "Parts table", path: "C:\\parts.csv"},
  unchosen: {kind: "file", label: "Unchosen"}
}, examples: [
  {input: "", files: {parts: "fixture.txt"}, expect: ["Fixture"]},
  "",
  {input: "", files: {parts: "missing.csv"}},
]};
export function items(ctx) {
  try { return [{title: ctx.readText("parts")}]; } catch (_) {}
  try { ctx.readText("unchosen"); } catch (_) {}
  return [{title: "Fallback"}];
}
"#);
    let dir = path.parent().unwrap();
    fs::write(dir.join("fixture.txt"), "Fixture").unwrap();
    let live = dir.join("live.txt");
    fs::write(&live, "Live").unwrap();
    let services = Some(Arc::new(TestFiles { live, ..Default::default() }) as Arc<dyn Services>);
    let offline = test_extension(&path, &TestOptions { services: services.clone(), ..Default::default() });
    assert!(offline.examples[0].ok, "{offline}");
    assert_eq!(offline.examples[1].error.as_ref().unwrap().message, "Parts table is not set; add files to the example");
    assert_eq!(offline.examples[2].error.as_ref().unwrap().message, "Unchosen is not set; add files to the example");
    let online = test_extension(&path, &TestOptions { online: true, services, ..Default::default() });
    assert!(online.ok, "{online}");
    assert!(online.examples.iter().all(|example| example.rows[0].title == "Live"), "{online}");
}

#[test]
fn files_are_allowed_in_items_and_actions_and_report_read_failures() {
    let dir = tmpdir("files-live");
    fs::write(dir.join("search.js"), r#"
export const meta = {api: 1, keyword: "search", files: {chosen: {kind: "file"}}};
export function search(q, ctx) { return ctx[q]("chosen"); }
"#).unwrap();
    fs::write(dir.join("items.js"), r#"
export const meta = {api: 1, keyword: "items", files: {
  chosen: {kind: "file"},
  unset: {kind: "file", label: "Parts table"},
  network: {kind: "file", path: "\\\\server\\share\\parts.csv"},
}};
export function items(ctx) {
  return [{title: ctx.readText("chosen"), actions: ["chosen", "unset", "unknown", "network"]
    .map(name => ({title: name, run: name}))}];
}

export function chosen(row, ctx) { return ctx.readText("chosen"); }
export function unset(row, ctx) { return ctx.readText("unset"); }
export function unknown(row, ctx) { return ctx.readText("unknown"); }
export function network(row, ctx) { return ctx.readText("network"); }
export function detail(row, ctx) { return ctx.listFiles("chosen"); }
"#).unwrap();
    let live = dir.join("parts.csv");
    fs::write(&live, "Part number").unwrap();
    let services = Arc::new(TestFiles { live: live.clone(), ..Default::default() });
    let host = ExtHost::start(vec![dir], None).with_services(services.clone());
    for method in ["readText", "listFiles"] {
        let rows = run(&host, "search", method, None);
        assert_eq!(rows[0].title, "search: readText: use it in items or an action");
    }
    let items = host.items("items", None).recv().unwrap().rows.unwrap();
    let row = &items[0];
    assert_eq!(row.title, "Part number");
    assert_eq!(host.detail("items", row).recv().unwrap().result.unwrap_err(), "readText: use it in items or an action");
    let action = |index| host.run_action("items", index, row).recv().unwrap().result;
    assert_eq!(action(0).unwrap().message, "Part number");
    assert_eq!(action(1).unwrap_err(), "readText: Parts table is not set");
    assert_eq!(action(2).unwrap_err(), "readText: unknown is not set");
    assert_eq!(action(3).unwrap_err(), r"readText: can't reach \\server\share");
    fs::remove_file(live).unwrap();
    assert_eq!(action(0).unwrap_err(), "readText: can't find parts.csv");
    assert_eq!(services.logs.lock().unwrap().last().unwrap(), "ext: read items.chosen failed: can't find parts.csv");
    let failed = host.items("items", None).recv().unwrap();
    assert_eq!(failed.rows.unwrap_err(), "readText: can't find parts.csv");
    assert_eq!(failed.file_issue, Some(("chosen".into(), hikidashi_core::ext_view::FileIssue::Missing("parts.csv".into()))));
}

#[test]
fn items_reports_only_locations_read_successfully_before_a_failure() {
    use std::time::{SystemTime, UNIX_EPOCH};

    let dir = tmpdir("partial-file-reads");
    fs::write(dir.join("partial.js"), r#"
export const meta = {api: 1, keyword: "partial", files: {
  chosen: {kind: "file"},
  network: {kind: "file", path: "\\\\server\\share\\parts.csv"},
  unread: {kind: "file"},
}};
export function items(ctx) {
  ctx.readText("chosen");
  ctx.readText("network");
  return [];
}
"#).unwrap();
    let live = dir.join("parts.csv");
    fs::write(&live, "Part number").unwrap();
    let services = Arc::new(TestFiles { live: live.clone(), ..Default::default() });
    let host = ExtHost::start(vec![dir], None).with_services(services);

    let now = || SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
    let before = now();
    let failed = host.items("partial", None).recv().unwrap();
    assert_eq!(failed.rows.unwrap_err(), r"readText: can't reach \\server\share");
    assert_eq!(failed.file_reads.len(), 1);
    let (name, at) = failed.file_reads.into_iter().next().unwrap();
    assert_eq!(name, "chosen");
    assert!((before..=now()).contains(&at));

    fs::remove_file(live).unwrap();
    let failed = host.items("partial", None).recv().unwrap();
    assert_eq!(failed.rows.unwrap_err(), "readText: can't find parts.csv");
    assert!(failed.file_reads.is_empty());
}

#[test]
fn files_read_timeout_returns_without_waiting_for_the_backend() {
    let dir = tmpdir("files-timeout");
    fs::write(dir.join("slow.txt"), "late").unwrap();
    fs::write(dir.join("slow.js"), r#"
export const meta = {api: 1, keyword: "slow", files: {source: {kind: "file"}}};
export function items(ctx) { return [{title: ctx.readText("source")}]; }
"#).unwrap();
    let services = Arc::new(TestFiles { live: dir.join("slow.txt"), ..Default::default() });
    let host = ExtHost::start(vec![dir], None).with_services(services.clone());
    let started = Instant::now();
    let outcome = host.items("slow", None).recv().unwrap();
    assert_eq!(outcome.rows.unwrap_err(), "readText: timed out");
    assert!(started.elapsed() < std::time::Duration::from_millis(3100));
}

impl Services for ReadingServices {
    fn run(&self, command: &RunCommand, _: Instant, _: &AtomicBool) -> Result<RunResult, RunError> {
        Ok(RunResult { stdout: command.args.join("\r\n"), ..Default::default() })
    }

    fn local_now(&self) -> i64 {
        2 * 86_400 + 310
    }

    fn clipboard_history(&self, limit: usize) -> Vec<ClipboardEntry> {
        (0..205).take(limit).map(|i| ClipboardEntry {
            id: i as u64 + 1,
            available: i != 1,
            text: if i == 1 { String::new() } else { format!("Copy {i}") },
            files: if i == 1 { vec![r"C:\Docs\note.txt".into(), r"C:\Docs\folder".into()] } else { vec![] },
            at: 1000 - i as u64,
        }).collect()
    }

    fn calendar_events(&self, range: CalendarRange) -> Vec<CalendarEvent> {
        // 範囲の先頭と末尾にかかる予定, および範囲の外の予定.
        [(1, "Before"), (2, "Today"), (8, "Last default day"), (9, "Next week"), (31, "First of February")]
            .into_iter().filter(|(day, _)| (range.from..range.until).contains(&(day * 86_400)))
            .map(|(day, subject)| CalendarEvent {
                id: format!("event-{day}"),
                subject: subject.into(),
                location: "Room A".into(),
                start: "1970-01-03T00:00".into(),
                end: "1970-01-04T00:00".into(),
                all_day: true,
            }).collect()
    }

    fn calendar_status(&self) -> CalendarStatus {
        CalendarStatus { read_at: 12_345, reading: true, error: "Could not read the calendar".into() }
    }

    fn processes(&self) -> Vec<Process> {
        vec![
            Process {
                pid: 100, name: "notepad.exe".into(), path: r"C:\Windows\notepad.exe".into(),
                titles: vec!["Second note".into(), "First note".into()], description: "Notepad".into(),
                explorer: None, started_at: Some(1000),
            },
            Process { pid: 101, name: "background.exe".into(), path: "".into(), titles: vec![], description: "".into(),
                explorer: None, started_at: Some(2000) },
            Process { pid: 102, name: "Explorer.EXE".into(), path: "".into(), titles: vec![], description: "".into(),
                explorer: Some(ExplorerProcess { action: "close", folders: 2 }), started_at: Some(3000) },
            Process { pid: 103, name: "explorer.exe".into(), path: "".into(), titles: vec![], description: "".into(),
                explorer: None, started_at: None },
        ]
    }
}

#[test]
fn service_results_and_options_from_extension_host() {
    let path = trial_source("read-services", r#"
export const meta = { api: 1, keyword: "reads", uses: ["clipboard-history", "calendar", "processes"] };
export function search(q, ctx) {
  function normalized(value) {
    if (Array.isArray(value)) return value.map(normalized);
    if (value && typeof value === "object") {
      return Object.fromEntries(Object.keys(value).sort().map(k => [k, normalized(value[k])]));
    }
    return value;
  }
  function check(value, expected) {
    if (JSON.stringify(normalized(value)) !== JSON.stringify(normalized(expected))) {
      throw Error("Expected " + JSON.stringify(expected));
    }
  }
  if (q === "clipboard") {
    const clips = ctx.clipboardHistory();
    check(clips.length, 20);
    check(clips[0], {id: 1, available: true, at: 1000, files: [], text: "Copy 0"});
    check(clips[1], {id: 2, available: false, at: 999, files: ["C:\\Docs\\note.txt", "C:\\Docs\\folder"], text: ""});
    check(ctx.clipboardHistory({limit: 1}), [clips[0]]);
    check(ctx.clipboardHistory({limit: 0}), []);
    check(ctx.clipboardHistory({limit: 999}).length, 200);
  } else if (q === "calendar") {
    const events = ctx.calendarEvents();
    check(events[0], {allDay: true, end: "1970-01-04T00:00", id: "event-2", location: "Room A",
                      start: "1970-01-03T00:00", subject: "Today"});
    check(events.map(e => e.subject), ["Today", "Last default day"]);
    check(ctx.calendarEvents({from: "1970-01-02", to: "1970-01-02"}).map(e => e.subject), ["Before"]);
    check(ctx.calendarEvents({from: "1970-01-02", to: "1970-02-01"}).at(-1).subject, "First of February");
    check(ctx.calendarEvents({from: "1970-01-02"}).map(e => e.subject), ["Before", "Today"]);
    check(ctx.calendarEvents({to: "1970-01-03"}).map(e => e.subject), ["Today"]);
    check(ctx.calendarEvents({from: "2000-02-29", to: "2000-02-29"}), []);
    check(ctx.calendarStatus(), {error: "Could not read the calendar", readAt: 12345, reading: true});
  } else if (q === "processes") {
    check(ctx.processes(), [
      {description: "Notepad", name: "notepad.exe", path: "C:\\Windows\\notepad.exe", pid: 100,
       title: "Second note", titles: ["Second note", "First note"]},
      {description: "", name: "background.exe", path: "", pid: 101, title: "", titles: []},
      {description: "", name: "Explorer.EXE", path: "", pid: 102, title: "", titles: [], explorer: {action: "close", folders: 2}},
      {description: "", name: "explorer.exe", path: "", pid: 103, title: "", titles: [], explorer: null}
    ]);
  } else {
    const error = (options) => {
      try { ctx.calendarEvents(options); } catch (e) { if (e instanceof Error) return e.message; }
    };
    check(error({from: "1970-01-02", to: "1970-02-02"}), "calendarEvents: the range must be 31 days or less");
    check(error({from: "2100-02-29", to: "2100-03-03"}), "calendarEvents: from must be a date in YYYY-MM-DD format");
  }
  return [{title: "Read " + q}];
}
"#);
    let host = ExtHost::start(vec![path.parent().unwrap().to_owned()], None).with_services(Arc::new(ReadingServices));
    for query in ["clipboard", "calendar", "processes", "bad dates"] {
        let rows = run(&host, "reads", query, None);
        assert_eq!(rows[0].title, format!("Read {query}"), "{:?}", rows[0]);
    }
}

#[test]
fn trial_service_fixtures_and_empty_values() {
    let path = trial_source("read-service-fixtures", r#"
export const meta = {api: 1, keyword: "reads", uses: ["clipboard-history", "calendar", "processes"], examples: [
  {input: "", services: {
    clipboardHistory: [{text: "Recent copy", files: [], at: 7}, {text: "Older copy", files: [], at: 6},
                       {id: 200, available: false, text: "", files: ["missing.txt"], at: 5}],
    calendarEvents: [{id: "outside", subject: "Outside requested range", location: "",
                      start: "2020-01-01T12:00", end: "2020-01-01T13:00", allDay: false}],
    calendarStatus: {readAt: 7, reading: true, error: "Fixture"},
    processes: [{pid: 1, name: "mock.exe", path: "", title: "", titles: [], description: ""},
                {pid: 2, name: "explorer.exe", explorer: {action: "restart", folders: 3}}]
  }, expect: ["Recent copy · Outside requested range"], action: "describe", expectMessage: "Fixture", detail: true},
  {input: "", expect: ["Empty"]}
]};
export function items(ctx) {
  const clips = ctx.clipboardHistory({limit: 1});
  const events = ctx.calendarEvents({from: "1970-01-01", to: "1970-01-01"});
  const status = ctx.calendarStatus();
  const procs = ctx.processes();
  if (!clips.length) {
    if (events.length || procs.length || status.readAt !== 0 || status.reading !== false || status.error !== "") {
      throw Error("Expected empty values");
    }
    return [{title: "Empty"}];
  }
  if (clips.length !== 1 || procs[0].name !== "mock.exe" || status.readAt !== 7 || !status.reading) {
    throw Error("Expected fixture values");
  }
  const allClips = ctx.clipboardHistory();
  if (clips[0].id !== 1 || allClips[1].id !== 2 || allClips[1].available !== true ||
      allClips[2].id !== 200 || allClips[2].available !== false ||
      procs[1].explorer.action !== "restart" || procs[1].explorer.folders !== 3) {
    throw Error("Wrong clipboard or Explorer fixture values");
  }
  return [{title: clips[0].text + " · " + events[0].subject, actions: [{title: "Describe", run: "describe"}]}];
}
export function describe(row, ctx) { return ctx.calendarStatus().error; }
export function detail(row, ctx) { return ctx.processes()[0].name; }
"#);
    let report = test_extension(&path, &TestOptions { services: Some(Arc::new(ReadingServices)), ..Default::default() });
    assert!(report.ok, "{report}");
    assert_eq!(report.examples[0].detail.as_deref(), Some("mock.exe"));
    assert_eq!(report.examples[1].rows[0].title, "Empty");
}

#[test]
fn trial_services_check_declarations_and_online_uses_the_host() {
    let path = trial_source("read-services-no-permission", r#"
export const meta = {api: 1, keyword: "reads", examples: [
  {input: "clipboardHistory", services: {clipboardHistory: []}},
  "calendarEvents", "calendarStatus", "processes"
]};
export function search(q, ctx) { return ctx[q](); }
"#);
    let report = test_extension(&path, &TestOptions::default());
    assert!(!report.ok);
    for (example, permission) in report.examples.iter().zip(["clipboard-history", "calendar", "calendar", "processes"]) {
        assert_eq!(example.error.as_ref().unwrap().message, format!("Error: Add \"{permission}\" to meta.uses."));
    }

    let path = trial_source("read-services-online", r#"
export const meta = {api: 1, keyword: "reads", uses: ["clipboard-history"], examples: [
  {input: "", services: {clipboardHistory: [{text: "Fixture copy", files: [], at: 100}]}}
]};
export function search(q, ctx) { return [{title: ctx.clipboardHistory()[0].text}]; }
"#);
    let report = test_extension(&path, &TestOptions {
        online: true, services: Some(Arc::new(ReadingServices)), ..TestOptions::default()
    });
    assert!(report.ok, "{report}");
    assert_eq!(report.examples[0].rows[0].title, "Copy 0");
}

#[test]
fn offline_calendar_default_date_uses_supplied_local_today() {
    let path = trial_source("calendar-local-today", r#"
export const meta = {api: 1, keyword: "date", uses: ["calendar"], examples: [""]};
export function search(q, ctx) {
  ctx.calendarEvents({to: "1970-02-01"});
  return [{title: "ok"}];
}
"#);
    let report = test_extension(&path, &TestOptions {
        local_today: Some(1), ..TestOptions::default()
    });
    assert!(report.ok, "{report}");
}

#[test]
fn run_program_paths_ignore_only_relative_entries() {
    let path = trial_source("run-paths", r#"
export const meta = {api: 1, keyword: "paths", run: {
  relative: {program: "tools\\helper.exe", typing: true},
  cmd: {program: "tools\\helper.cmd"},
  dot: {program: ".\\x.exe"},
  slash: {program: "sub/x.exe"},
  filename: {program: "where.exe"},
  absolute: {program: "C:\\x\\y.exe"},
  env: {program: "%LOCALAPPDATA%\\x\\y.exe"},
}};
export function search() { return []; }
"#);
    let host = ExtHost::start(vec![path.parent().unwrap().to_owned()], None);
    let [meta] = host.list().try_into().unwrap();
    assert_eq!(meta.run.iter().map(|spec| spec.program.as_str()).collect::<Vec<_>>(),
        [r"C:\x\y.exe", r"%LOCALAPPDATA%\x\y.exe", "where.exe"]);
    let warnings = load_warnings(&host);
    assert_eq!(warnings.iter().map(|(_, warning)| warning.as_str()).collect::<Vec<_>>(), [
        "run.cmd: program must be a file name or an absolute path",
        "run.dot: program must be a file name or an absolute path",
        "run.relative: program must be a file name or an absolute path",
        "run.slash: program must be a file name or an absolute path",
    ]);
    assert_eq!(meta.wait_ms, 0);
}

#[test]
fn run_checks_declarations_typing_and_values_before_using_a_reply() {
    let path = trial_source("run-errors", r#"
export const meta = {api: 1, keyword: "errors", run: {
  find: {program: "where.exe", typing: true, args: ["{name}"]},
  selected: {program: "where.exe"},
}, examples: ["missing", "nul", "unknown", "typing", "missing reply", "caught missing reply"]};
export function search(q, ctx) {
  if (q === "missing") ctx.run("find", {});
  if (q === "nul") ctx.run("find", {name: "notepad\0.exe"});
  if (q === "unknown") ctx.run("unknown");
  if (q === "typing") ctx.run("selected");
  if (q === "missing reply") ctx.run("find", {name: "notepad.exe"});
  if (q === "caught missing reply") {
    try { ctx.run("find", {name: "notepad.exe"}); } catch {}
  }
  return [];
}
"#);
    let report = test_extension(&path, &TestOptions::default());
    let errors = report.examples.iter().map(|example| example.error.as_ref().unwrap().message.as_str())
        .collect::<Vec<_>>();
    assert_eq!(errors, [
        r#"Error: run "find" needs {name}"#,
        r#"Error: run "find": values can't contain NUL"#,
        r#"Error: Add "unknown" to meta.run."#,
        r#"Error: run "selected" can't run while typing. Add typing: true to meta.run.selected."#,
        r#"no reply for run "find" in example 5. Add it to examples[4].services.run."#,
        r#"no reply for run "find" in example 6. Add it to examples[5].services.run."#,
    ]);
}

#[test]
fn run_example_replies_and_background_start_are_used_without_running_programs() {
    let path = trial_source("run-fixtures", r#"
export const meta = {api: 1, keyword: "fixtures", run: {
  find: {program: "where.exe", typing: true, args: ["{name}"]},
  selected: {program: "where.exe", args: ["{name}"]},
}, examples: [
  {input: "check", expect: ["Tool found"], action: "act", expectMessage: "Done",
   services: {run: {find: {code: 17, stdout: "First output line\r\nSecond output line", stderr: "Private stderr line"}, selected: {}}}},
  {input: "background-argument", expect: ["Background"], action: "background"},
]};
export function search(q, ctx) {
  if (q === "background-argument") return [{title: "Background", actions: [{title: "Background", run: "background"}]}];
  const result = ctx.run("find", {name: "private-argument"});
  if (result.code !== 17 || result.stdout !== "First output line\r\nSecond output line" ||
      result.stderr !== "Private stderr line") throw Error("Wrong fixture");
  return [{title: "Tool found", subtitle: result.stdout.split("\r\n")[0], actions: [{title: "Run", run: "act"}]}];
}
export function act(row, ctx) {
  const result = ctx.run("selected", {name: row.value});
  if (result.code !== 0 || result.stdout !== "" || result.stderr !== "") throw Error("Wrong default");
  return "Done";
}
export function background(row, ctx) {
  return {start: {run: "selected", values: {name: "a"}}};
}
"#);
    let report = test_extension(&path, &TestOptions::default());
    assert!(report.ok, "{report}");
    assert_eq!(report.examples[1].notes, [r#"would start "selected""#]);
    assert!(report.to_string().contains("example 2 \"background-argument\": OK"));
    for rendered in [report.to_string(), report.to_json().to_string()] {
        for hidden in ["First output line", "Second output line", "Private stderr line", "private-argument"] {
            assert!(!rendered.contains(hidden), "{rendered}");
        }
    }
}

#[test]
fn online_run_uses_the_host_and_background_action_prepares_its_arguments() {
    let path = trial_source("run-online", r#"
export const meta = {api: 1, keyword: "test", run: {
  find: {program: "where.exe", typing: true, args: ["{name}"]},
  selected: {program: "where.exe", args: ["{n}/{n}", "prefix {name}", "keep {not-a-key}"]},
}, examples: [{input: "", services: {run: {find: {stdout: "Offline reply"}}}, action: "act"}]};
export function search(q, ctx) {
  if (ctx.run("find", {name: 1e21}).stdout !== String(1e21)) throw Error("Wrong reply or number conversion");
  return [{title: "Ready"}];
}
export function act(row, ctx) {
  return {start: {run: "selected", values: {n: 1e21, name: 'some "name"'}}};
}
"#);
    let services = Arc::new(ReadingServices);
    let report = test_extension(&path, &TestOptions {
        online: true, services: Some(services.clone()), ..Default::default()
    });
    assert!(report.ok, "{report}");
    assert_eq!(report.examples[0].notes, ["not checked online", r#"skipped action "act" (online)"#]);

    let host = ExtHost::start(vec![path.parent().unwrap().to_owned()], None).with_services(services);
    let [meta] = host.list().try_into().unwrap();
    assert_eq!(meta.wait_ms, 100);
    let search = host.search(&meta.keyword, "1e+21", None, next_gen()).recv().unwrap();
    assert_eq!(search.rows[0].title, "Ready");
    assert_eq!(search.log_redactions.redact("1e+21"), "1e+21");
    let outcome = host.run_action(&meta.name, 0, action_row("")).recv().unwrap().result.unwrap();
    let Some(ActionEffect::Start(command)) = outcome.effect else { panic!("expected a background program") };
    assert_eq!(command.name, "selected");
    assert_eq!(command.program, "where.exe");
    assert_eq!(command.args, ["1e+21/1e+21", r#"prefix some "name""#, "keep {not-a-key}"]);
}

#[test]
fn write_action_effects_are_parsed_and_reported_without_their_payloads() {
    let path = trial_source("write-effect-results", r#"
const results = {
  chatgpt: {chatgpt: "問🙂"},
  paste: {paste: "貼🦀!"},
  kill: {kill: [17, 4294967295]},
  closeKill: {kill: [17], close: true},
  keepKill: {kill: [17], close: false},
  https: {open: "https://example.com/path?query=private"},
  http: {open: "http://example.com/"},
  settings: {open: "ms-settings:display?settings-private"},
  off: {system: "displayOff"},
  lock: {system: "lock"},
  calendar: {calendar: {open: "private-event-id"}},
  clipPaste: {clipboardHistory: {paste: 42}},
  clipCopy: {clipboardHistory: {copy: 43}},
  clipDelete: {clipboardHistory: {delete: 44}},
};
export const meta = {api: 1, keyword: "test", uses: ["chatgpt", "kill", "calendar", "clipboard-history"],
  examples: Object.keys(results).map(input => ({input, action: "act"}))};
export function search(q) { return [{title: q, copy: q, paste: "unused", actions: [{title: "Run", run: "act"}]}]; }
export function act(row) {
  const close = row.value === "kill" ? {} : { close: true };
  return { ...close, ...results[row.value], message: "unused private message", refresh: true };
}
"#);
    let host = ExtHost::start(vec![path.parent().unwrap().to_owned()], None);
    let [meta] = host.list().try_into().unwrap();
    let cases = [
        ("chatgpt", ActionEffect::ChatGpt("問🙂".into()), "would ask ChatGPT (2 chars)"),
        ("paste", ActionEffect::Paste("貼🦀!".into()), "would paste 3 chars"),
        ("kill", ActionEffect::Kill(vec![17, u32::MAX]), "would end 2 processes"),
        ("closeKill", ActionEffect::Kill(vec![17]), "would end 1 processes"),
        ("keepKill", ActionEffect::Kill(vec![17]), "would end 1 processes"),
        ("https", ActionEffect::Open("https://example.com/path?query=private".into()), "would open https://example.com/path"),
        ("http", ActionEffect::Open("http://example.com/".into()), "would open http://example.com/"),
        ("settings", ActionEffect::Open("ms-settings:display?settings-private".into()), "would open ms-settings:display"),
        ("off", ActionEffect::System(SystemEffect::DisplayOff), "would run system displayOff"),
        ("lock", ActionEffect::System(SystemEffect::Lock), "would run system lock"),
        ("calendar", ActionEffect::CalendarOpen("private-event-id".into()), "would open a calendar item"),
        ("clipPaste", ActionEffect::ClipboardHistory(ClipboardHistoryEffect::Paste(42)), "would paste clipboard item 42"),
        ("clipCopy", ActionEffect::ClipboardHistory(ClipboardHistoryEffect::Copy(43)), "would copy clipboard item 43"),
        ("clipDelete", ActionEffect::ClipboardHistory(ClipboardHistoryEffect::Delete(44)), "would delete clipboard item 44"),
    ];
    let report = test_extension(&path, &TestOptions::default());
    assert!(report.ok, "{report}");
    assert_eq!(report.examples.len(), cases.len());
    for ((input, effect, note), example) in cases.into_iter().zip(&report.examples) {
        let row = run(&host, &meta.keyword, input, None).remove(0);
        let outcome = host.run_action(&meta.name, 0, &row).recv().unwrap().result.unwrap();
        assert_eq!(outcome.effect, Some(effect));
        assert_eq!(outcome.close, input == "closeKill");
        assert!(!outcome.refresh);
        assert!(outcome.message.is_empty());
        assert_eq!(example.notes, [note]);
        assert!(example.message.is_none());
    }
}

#[test]
fn action_effect_does_not_satisfy_expect_message() {
    let path = trial_source("effect-expect-message", r#"
export const meta = {api: 1, keyword: "test", examples: [
  {input: "go", action: "act", expectMessage: "Done"}
]};
export function search() { return [{title: "Ready", actions: [{title: "Run", run: "act"}]}]; }
export function act() { return {paste: "text"}; }
"#);
    let report = test_extension(&path, &TestOptions::default());
    assert!(!report.ok, "{report}");
    let [example] = &report.examples[..] else { panic!("{report}") };
    assert_eq!(example.notes, ["would paste 4 chars"]);
    assert!(example.message.is_none());
    assert_eq!(example.error.as_ref().unwrap().message, "action message did not contain expectMessage");
}

#[test]
fn write_action_rejects_conflicting_effects_and_invalid_values() {
    let path = trial_source("write-effect-errors", r#"
const results = {
  conflict: {paste: "text", open: "https://example.com"},
  startConflict: {open: "https://example.com", start: {run: "tool"}},
  clipboardConflict: {clipboardHistory: {paste: 1}, kill: [17]},
  chatgpt: {chatgpt: 123},
  paste: {paste: null},
  kill: {kill: 123},
  killString: {kill: ["123"]},
  killFraction: {kill: [12.3]},
  killNegative: {kill: [-1]},
  killOverflow: {kill: [4294967296]},
  open: {open: true},
  file: {open: "file:///example"},
  space: {open: " https://example.com"},
  system: {system: false},
  sleep: {system: "sleep"},
  calendar: {calendar: [{open: "item"}]},
  calendarId: {calendar: {open: 123}},
  start: {start: "tool"},
  clipboardArray: {clipboardHistory: [{paste: 1}]},
  clipboardEmpty: {clipboardHistory: {}},
  clipboardStringId: {clipboardHistory: {copy: "1"}},
  clipboardFractionalId: {clipboardHistory: {delete: 1.5}},
  clipboardNullId: {clipboardHistory: {paste: null}},
  clipboardConflictingActions: {clipboardHistory: {paste: 1, copy: 2}},
};
export const meta = {api: 1, keyword: "test", uses: ["chatgpt", "kill", "calendar", "clipboard-history"],
  run: {tool: {program: "where.exe"}}, examples: Object.keys(results).map(input => ({input, action: "act"}))};
export function search(q) { return [{title: q, actions: [{title: "Run", run: "act"}]}]; }
export function act(row) { return results[row.title]; }
"#);
    let conflict = "Return only one of chatgpt, paste, kill, open, system, calendar, start, clipboardHistory.";
    let kill = "kill must be an array of process IDs.";
    let open = "open must start with https://, http:// or ms-settings:";
    let calendar = "calendar must be an object with a string open ID.";
    let clipboard = "clipboardHistory must be an object with one numeric paste, copy, or delete ID.";
    let report = test_extension(&path, &TestOptions::default());
    assert!(!report.ok);
    let expected = [conflict, conflict, conflict, "chatgpt must be a string.", "paste must be a string.",
        kill, kill, kill, kill, kill, "open must be a string.", open, open, "system must be a string.",
        "system must be \"displayOff\" or \"lock\".", calendar, calendar, "start must be an object with run and values",
        clipboard, clipboard, clipboard, clipboard, clipboard, clipboard];
    assert_eq!(report.examples.len(), expected.len());
    for (example, reason) in report.examples.iter().zip(expected) {
        assert_eq!(example.error.as_ref().unwrap().message, format!("Error: {reason}"));
    }
}

#[test]
fn write_action_requires_each_effects_own_service_declaration() {
    let path = trial_source("write-effect-permissions", r#"
const results = {chatgpt: {chatgpt: "question"}, kill: {kill: [17]}, calendar: {calendar: {open: "item"}},
                 "clipboard-history": {clipboardHistory: {paste: 1}}};
export const meta = {api: 1, keyword: "test", uses: ["processes"],
  examples: Object.keys(results).map(input => ({input, action: "act"}))};
export function search(q) { return [{title: q, actions: [{title: "Run", run: "act"}]}]; }
export function act(row) { return results[row.title]; }
"#);
    let host = ExtHost::start(vec![path.parent().unwrap().to_owned()], None);
    let [meta] = host.list().try_into().unwrap();
    let report = test_extension(&path, &TestOptions::default());
    assert!(!report.ok);
    assert_eq!(report.examples.len(), 4);
    for (service, example) in ["chatgpt", "kill", "calendar", "clipboard-history"].into_iter().zip(&report.examples) {
        let row = run(&host, &meta.keyword, service, None).remove(0);
        let outcome = host.run_action(&meta.name, 0, &row).recv().unwrap().result;
        let reason = format!("Add \"{service}\" to meta.uses.");
        assert_eq!(outcome.unwrap_err(), reason);
        assert_eq!(example.error.as_ref().unwrap().message, format!("Error: {reason}"));
    }
}

#[test]
fn search_reads_row_appearance_and_warns_about_invalid_fields() {
    let h = ext_host("search-style", r#"
export const meta = { api: 1, keyword: "style" };
export function search() {
    return [
        { title: "甲😀乙丙丁", subtitle: "予定あり", icon: "calendar", dim: true,
          tag: { text: "予定😀45678901234567", warn: true }, enter: "none",
          bold: [[3, 9], [-2, 2], [1, 4], [4, 2]], subtitleBold: [[1, 99]] },
        { title: "Clipboard", icon: "clipboard", tag: "" },
        { title: "Editor", icon: { file: "C:\\Editor.exe" }, tag: "App" },
        { title: "Calculate", icon: "calc" },
        { title: "Unknown", icon: "other" },
        { title: "Invalid", icon: 7, tag: { text: "tag", warn: "yes" }, dim: "yes", bold: [[0, "4"]] }
    ];
}
"#, None);
    let result = h.search("style", "", None, 0).recv().unwrap();
    let styles: Vec<_> = result.rows.iter().map(|row| &row.style).collect();
    assert_eq!(styles[0], &RowStyle {
        icon: Some(RowIcon::Calendar),
        tag: Some(RowTag { text: "予定😀4567890123456".into(), warn: true }),
        dim: true, enter_none: true, bold: vec![(0, 5)], subtitle_bold: vec![(1, 4)],
    });
    assert_eq!(styles[1].icon, Some(RowIcon::Clipboard));
    assert_eq!(styles[1].tag.as_ref().unwrap().text, "");
    assert_eq!(styles[2].icon, Some(RowIcon::File(r"C:\Editor.exe".into())));
    assert_eq!(styles[2].tag, Some(RowTag { text: "App".into(), warn: false }));
    assert_eq!(styles[3].icon, Some(RowIcon::Calc));
    assert_eq!(styles[4], &RowStyle::default());
    assert_eq!(styles[5], &RowStyle::default());
    assert_eq!(result.warnings, [
        "row 5: unknown icon \"other\"", "row 6: invalid icon", "row 6: invalid tag", "row 6: invalid dim",
        "row 6: invalid bold",
    ]);
}

#[test]
fn search_and_items_accept_arrays_and_list_objects() {
    let h = ext_host("search-options", r#"
export const meta = { api: 1, keyword: "rows" };
const rows = [{title: "First"}, {title: "Second"}, {title: "Third"}];
export function search(q) {
    if (q === "array") return rows;
    if (q === "none") return { rows, select: null, top: 1, status: "Reading" };
    if (q === "invalid") return { rows, select: "1" };
    return { rows, select: 2, top: 1 };
}
"#, None);
    let search = |q| h.search("rows", q, None, 0).recv().unwrap();
    let array = search("array");
    let none = search("none");
    let positioned = search("");
    assert_eq!(array.rows, positioned.rows);
    assert_eq!(array.options.position(3, 2, true, None), (0, Some(0)));
    assert!(!array.options.logs_position());
    assert_eq!(none.options.position(3, 2, true, None), (1, None));
    assert_eq!(none.options.status.as_deref(), Some("Reading"));
    assert!(none.options.logs_position());
    assert_eq!(positioned.options.position(3, 2, true, None), (1, Some(2)));
    assert!(search("invalid").failed);

    let h = ext_host("items-options", r#"
export const meta = { api: 1, keyword: "list" };
export function items(ctx) {
    const rows = [{title: "First"}, {title: "Second"}, {title: "Third"}];
    return ctx.options.array ? rows : { rows, select: null, top: 2, status: "Cached" };
}
"#, None);
    let items = || h.items("test", None).recv().unwrap();
    let object = items();
    assert_eq!(object.options.position(3, 2, true, None), (2, None));
    assert_eq!(object.options.position(3, 2, false, None), (0, Some(0)));
    assert_eq!(object.options.status.as_deref(), Some("Cached"));
    h.set_options([("test".into(), [("array".into(), "on".into())].into())].into());
    let array = items();
    assert_eq!(array.rows, object.rows);
    assert_eq!(array.options.position(3, 2, true, None), (0, Some(0)));
}

#[test]
fn search_refresh_keeps_the_chosen_id_and_makes_it_visible() {
    let h = ext_host("search-keep", r#"
export const meta = { api: 1, keyword: "keep" };
export function search() {
    return { select: 0, top: 0, rows:
        [{ id: "inbox", title: "Inbox" }, { id: "drafts", title: "Drafts" }, { id: "sent", title: "Sent (6)" }]
    };
}
"#, None);
    let result = h.search("keep", "", None, 0).recv().unwrap();
    let position = |same_search, id| result.options.position(
        result.rows.len(), 2, true, retained_selection(same_search, id, &result.rows),
    );
    assert_eq!(position(true, Some("sent")), (1, Some(2)));
    assert_eq!(position(true, Some("deleted")), (0, Some(0)));
    assert_eq!(position(false, Some("sent")), (0, Some(0)));
    assert_eq!(position(true, None), (0, Some(0)));
    assert_eq!(ListOptions { select: Selection::Index(1), top: Some(9), ..ListOptions::default() }
        .position(4, 2, true, None), (1, Some(1)));
}

#[test]
fn items_read_word_subtitles_and_use_actions_only_without_an_explicit_kind() {
    let h = ext_host("items-appearance", r#"
export const meta = { api: 1, keyword: "items" };
const actions = [{title: "Show", run: "show"}];
export function show(row) { return row.value; }
export function items() {
    return [
        { title: "Editor", value: "main", words: ["editor.exe", {word: "Test 😀", subtitle: "Window: Test 😀"}],
          icon: {file: "editor.exe"}, dim: true, tag: "App", bold: [[0, 4]], subtitle: "Editor app",
          subtitleBold: [[7, 12]], actions },
        { title: "Copy", kind: "text", actions },
        { title: "Notice", enter: "none", actions },
        { title: "Default" },
        { title: "Broken", words: [{word: "test", subtitle: 5}] },
        { title: "Unknown icon", icon: "unknown" }
    ];
}
"#, None);
    let result = h.items("test", None).recv().unwrap();
    assert_eq!(result.skipped.iter().map(|(index, _)| *index).collect::<Vec<_>>(), [5]);
    assert_eq!(result.warnings, ["row 6: unknown icon \"unknown\""]);
    let rows = result.rows.unwrap();
    assert_eq!(rows.iter().map(ExtItem::enter_runs_action).collect::<Vec<_>>(), [true, false, false, false, false]);
    assert!(rows[2].style.enter_none);
    assert_eq!(rows[2].actions.len(), 1);
    assert_eq!(rows[0].words, [
        "editor.exe".into(),
        ItemWord::WithSubtitle { word: "Test 😀".into(), subtitle: "Window: Test 😀".into() },
    ]);
    assert_eq!(rows[0].style, RowStyle {
        icon: Some(RowIcon::File("editor.exe".into())),
        tag: Some(RowTag { text: "App".into(), warn: false }),
        dim: true, subtitle_bold: vec![(7, 10)], ..RowStyle::default()
    });
    let outcome = h.run_action("test", 0, &rows[0]).recv().unwrap().result.unwrap();
    assert_eq!(outcome.message, "main");
}

#[test]
fn meta_items_refresh_reads_open_with_examples_and_warns_for_other_values() {
    let d = tmpdir("items-open");
    for (name, field) in [("wanted", r#", itemsRefresh: "open""#), ("other", ", itemsRefresh: 5"), ("default", "")] {
        fs::write(d.join(format!("{name}.js")), format!(r#"
export const meta = {{ api: 1, keyword: "{name}", examples: [""] {field} }};
export function items() {{ return []; }}
"#)).unwrap();
    }
    let h = ExtHost::start(vec![d], None);
    let enabled: Vec<_> = h.list().into_iter().filter(|meta| meta.items_refresh_open).map(|meta| meta.name).collect();
    assert_eq!(enabled, ["wanted"]);
    assert_eq!(load_warnings(&h), [("other".into(), "itemsRefresh must be \"open\"".into())]);
}

#[test]
fn extension_examples_match_only_the_requested_row_fields() {
    let search = trial_source("test-search-style", r#"
export const meta = { api: 1, keyword: "trial", examples: [
    { input: "", expect: ["Legacy", {title: "Open", tag: {text: "Now"}, icon: "calendar",
      dim: true, bold: [[0, 2]], subtitleBold: [[0, 4]], enter: "none"}] },
    { input: "", expect: [{title: "Open", dim: false}] }
] };
export function search() {
    return { rows: [{title:"Legacy"}, {title: "Open", subtitle: "soon", tag: "Now", icon: "calendar",
      dim: true, bold: [[-1, 2]], subtitleBold: [[0, 9]], enter: "none"}], select: null };
}
"#);
    let report = test_extension(&search, &TestOptions::default());
    assert!(report.examples[0].ok, "{report}");
    assert!(!report.examples[1].ok);
    assert!(report.to_json().to_string().contains("to match dim"));

    let items = trial_source("test-items-style", r#"
export const meta = { api: 1, keyword: "trial", examples: [
  {input: "", expect: [{title: "Editor", words: ["exe", {word: "task", subtitle: "Window: task"}]}]},
  {input: "", expect: [{title: "Editor", words: ["exe", {word: "task", subtitle: "Other window"}]}]},
  {input: "", expect: [{title: "Editor", bold: [[0, 1]]}]}
] };
export function items() {
  return [{title: "Editor", tag: "App", words: ["exe", {word: "task", subtitle: "Window: task"}]}];
}
"#);
    let report = test_extension(&items, &TestOptions::default());
    assert!(report.examples[0].ok, "{report}");
    assert!(!report.examples[1].ok);
    assert!(report.examples[2].ok, "{report}");
    assert!(report.examples[2].notes.iter().any(|note| note.contains("expect.bold is not supported")));
    assert!(report.to_json().to_string().contains("to match words"));
}
