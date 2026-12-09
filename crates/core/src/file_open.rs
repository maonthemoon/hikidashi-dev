//! ファイルを開いた結果を, ランチャーの表示に反映する判断.

#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    NotFound(String),
    ServerNotResponding(String),
    Shell { file: String, code: u32 },
    Other(String),
}

impl Failure {
    pub fn message(&self) -> String {
        match self {
            Self::NotFound(path) => format!("Not found: {path}"),
            Self::ServerNotResponding(server) => format!(r"Server not responding: \\{server}"),
            Self::Shell { file, code } => format!("Could not open {file} (error {code})"),
            Self::Other(message) => message.clone(),
        }
    }
}

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Self::Other(message)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Completion {
    Finish,
    SaveOnly,
    ShowError(String),
    Ignore,
}

/// 成功した行の学習と履歴は常に保存し, 画面への反映だけ表示状態に応じて決める.
pub fn completion(same_visible_window: bool, result: &Result<(), Failure>) -> Completion {
    match (same_visible_window, result) {
        (true, Ok(())) => Completion::Finish,
        (false, Ok(())) => Completion::SaveOnly,
        (true, Err(error)) => Completion::ShowError(error.message()),
        (false, _) => Completion::Ignore,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn successful_open_finishes_only_the_window_that_started_it() {
        assert_eq!(completion(true, &Ok(())), Completion::Finish);
        assert_eq!(completion(false, &Ok(())), Completion::SaveOnly);
    }

    #[test]
    fn failed_open_leaves_the_window_with_the_reason_for_failure() {
        let path = r"C:\files\report.txt";
        let outcomes = [
            (Failure::Shell { file: path.into(), code: 5 }, r"Could not open C:\files\report.txt (error 5)"),
            (Failure::NotFound(path.into()), r"Not found: C:\files\report.txt"),
            (Failure::ServerNotResponding("192.0.2.1".into()), r"Server not responding: \\192.0.2.1"),
        ];
        for (failure, message) in outcomes {
            let result = Err(failure);
            assert_eq!(completion(true, &result), Completion::ShowError(message.into()));
            assert_eq!(completion(false, &result), Completion::Ignore);
        }
    }
}
