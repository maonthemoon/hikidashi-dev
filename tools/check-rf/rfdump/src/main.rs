use std::io::BufRead;
fn main() {
    for line in std::io::stdin().lock().lines() {
        let s = line.unwrap();
        let rows: Option<Vec<serde_json::Value>> = hikidashi_core::calc::evaluate(&s)
            .map(|c| c.rows.into_iter().map(|r| serde_json::json!({"v": r.value, "c": r.copy, "n": r.note})).collect());
        println!("{}", serde_json::json!({"in": s, "rows": rows}));
    }
}
