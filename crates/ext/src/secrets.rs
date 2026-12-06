//! 利用者の秘密のJSON. 読み書きと暗号化は本体で行う.

use crate::Options;

pub fn decode(bytes: &[u8]) -> Result<Options, String> {
    // ファイルの中身を理由に書かない.
    serde_json::from_slice(bytes).map_err(|_| "invalid secrets JSON".into())
}

pub fn encode(secrets: &Options) -> Result<Vec<u8>, String> {
    serde_json::to_vec(secrets).map_err(|_| "could not encode secrets JSON".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_json_round_trips_extensions_and_preserves_text() {
        let json = r#"{"memo":{"token":"日本語\"\n","empty":""},"tasks":{"token":"other"}}"#;
        let secrets = decode(json.as_bytes()).unwrap();
        assert_eq!(secrets["memo"]["token"], "日本語\"\n");
        assert_eq!(secrets["memo"]["empty"], "");
        assert_eq!(secrets["tasks"]["token"], "other");
        let encoded = encode(&secrets).unwrap();
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&encoded).unwrap(),
                   serde_json::from_str::<serde_json::Value>(json).unwrap());
        assert_eq!(decode(&encoded).unwrap(), secrets);
    }

    #[test]
    fn secrets_json_rejects_invalid_values_without_exposing_them() {
        let error = decode(br#"{"tasks":{"token":["private data"]}}"#).unwrap_err();
        assert!(!error.contains("private data"));
        assert!(decode(b"{}").unwrap().is_empty());
    }
}
