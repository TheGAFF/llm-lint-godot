#[derive(Clone, Copy)]
pub(crate) struct NativeFinding<'a> {
    pub rule: &'a str,
    pub level: &'a str,
    pub path: &'a str,
    pub line: Option<i64>,
    pub column: Option<i64>,
    pub message: Option<&'a str>,
}

#[derive(Clone, Debug)]
pub(crate) struct OwnedNativeFinding {
    pub rule: String,
    pub level: String,
    pub path: String,
    pub line: Option<i64>,
    pub column: Option<i64>,
    pub message: Option<String>,
}

impl OwnedNativeFinding {
    pub(crate) fn from_borrowed(finding: NativeFinding<'_>) -> Self {
        Self {
            rule: finding.rule.into(),
            level: finding.level.into(),
            path: finding.path.into(),
            line: finding.line,
            column: finding.column,
            message: finding.message.map(str::to_owned),
        }
    }

    pub(crate) fn to_json_v1(&self) -> serde_json::Value {
        let severity = if self.level == "warn" {
            "warning"
        } else {
            "error"
        };
        if let Some(message) = &self.message {
            serde_json::json!({
                "rule": self.rule,
                "severity": severity,
                "path": self.path,
                "line": self.line,
                "column": self.column,
                "message": message,
            })
        } else {
            serde_json::json!({
                "rule": self.rule,
                "severity": severity,
                "path": self.path,
                "line": self.line,
                "column": self.column,
            })
        }
    }
}
