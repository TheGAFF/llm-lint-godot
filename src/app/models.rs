use crate::{
    features::{
        configuration::helpers::native::NativeOverride,
        duplicates::models::{Category, WarningCounts},
    },
    shared::models::{AssetCoverageGap, DocumentSources, Outcome},
};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum OutputFormat {
    Compact,
    Detailed,
    Json,
    Ndjson,
}

impl OutputFormat {
    pub(super) fn parse(value: &str) -> Outcome<Self> {
        match value {
            "compact" => Ok(Self::Compact),
            "detailed" => Ok(Self::Detailed),
            "json" => Ok(Self::Json),
            "ndjson" => Ok(Self::Ndjson),
            _ => Err("--format expects compact, detailed, json, or ndjson".into()),
        }
    }

    pub(super) fn is_json(self) -> bool {
        self == Self::Json
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GroupBy {
    Flat,
    File,
    Rule,
}

impl GroupBy {
    pub(super) fn parse(value: &str) -> Outcome<Self> {
        match value {
            "file" => Ok(Self::File),
            "rule" => Ok(Self::Rule),
            _ => Err("--group-by expects file or rule".into()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum GitTargetMode {
    None,
    Changed,
    Since(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DuplicateWarnings {
    All,
    Category(Category),
}

impl DuplicateWarnings {
    pub(super) fn parse(value: &str) -> Outcome<Self> {
        if value == "all" {
            return Ok(Self::All);
        }
        Category::ALL
            .into_iter()
            .find(|category| category.label() == value)
            .map(Self::Category)
            .ok_or_else(|| "--duplicate-warnings expects production, test, capture, or all".into())
    }

    pub(super) fn includes(self, category: Category) -> bool {
        match self {
            Self::All => true,
            Self::Category(selected) => selected == category,
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct FilterOptions {
    pub errors_only: bool,
    pub rules: Vec<String>,
    pub limit: Option<usize>,
    pub max_per_rule: Option<usize>,
    pub summary_only: bool,
    pub group_by: GroupBy,
}

impl FilterOptions {
    const DEFAULT_COMPACT_LIMIT: usize = 50;
    const DEFAULT_COMPACT_PER_RULE: usize = 15;

    pub(super) fn effective_limit(&self, format: OutputFormat) -> Option<usize> {
        match self.limit {
            Some(0) => None,
            Some(value) => Some(value),
            None if format == OutputFormat::Compact => Some(Self::DEFAULT_COMPACT_LIMIT),
            None => None,
        }
    }

    pub(super) fn effective_max_per_rule(&self, format: OutputFormat) -> Option<usize> {
        match self.max_per_rule {
            Some(0) => None,
            Some(value) => Some(value),
            None if format == OutputFormat::Compact => Some(Self::DEFAULT_COMPACT_PER_RULE),
            None => None,
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct ReportOptions {
    pub format: OutputFormat,
    pub filter: FilterOptions,
    pub duplicate_warnings: Option<DuplicateWarnings>,
}

pub(super) struct CheckResult {
    pub status: i32,
    pub json: Option<serde_json::Value>,
}

impl CheckResult {
    pub(super) fn finish(self) -> Outcome<i32> {
        if let Some(report) = self.json {
            println!("{}", serde_json::to_string_pretty(&report)?);
        }
        Ok(self.status)
    }
}

pub(super) struct AnalysisOptions {
    pub doc_baseline: Option<String>,
    pub native: Option<NativeOverride>,
    pub report: ReportOptions,
    pub timings: bool,
    pub no_cache: bool,
    pub git_targets: GitTargetMode,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Severity {
    Error,
    Warning,
}

impl Severity {
    pub(super) fn tag(self) -> &'static str {
        match self {
            Self::Error => "E",
            Self::Warning => "W",
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Phase {
    Architecture,
    Native,
    Formatting,
    Duplicates,
}

#[derive(Clone, Debug, serde::Serialize)]
pub(super) struct UnifiedFinding {
    pub severity: Severity,
    pub phase: Phase,
    pub rule: String,
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_line: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub related: Vec<String>,
    #[serde(skip_serializing)]
    pub document_sources: Option<DocumentSources>,
}

impl UnifiedFinding {
    pub(super) fn sort_key(&self) -> (Severity, &str, usize, usize, &str, &str) {
        (
            self.severity,
            &self.path,
            self.line.unwrap_or(0),
            self.column.unwrap_or(0),
            &self.rule,
            &self.message,
        )
    }

    pub(super) fn compact_location(&self) -> String {
        match (self.line, self.end_line) {
            (Some(start), Some(end)) if end > start => {
                format!("{}:{start}-{end}:{}", self.path, self.rule)
            }
            (Some(line), _) => format!("{}:{line}:{}", self.path, self.rule),
            (None, _) => format!("{}:{}", self.path, self.rule),
        }
    }

    pub(super) fn relative_location(&self) -> String {
        match (self.line, self.end_line) {
            (Some(start), Some(end)) if end > start => format!(":{start}-{end}:{}", self.rule),
            (Some(line), _) => format!(":{line}:{}", self.rule),
            (None, _) => format!(":{}", self.rule),
        }
    }

    pub(super) fn detailed_location(&self) -> String {
        match (self.line, self.column) {
            (Some(line), Some(column)) => format!("{}:{line}:{column}", self.path),
            (Some(line), None) => format!("{}:{line}", self.path),
            (None, _) => self.path.clone(),
        }
    }
}

#[derive(Debug)]
pub(super) struct DuplicateOverview {
    pub warnings: usize,
    pub warnings_by_category: WarningCounts,
}

#[derive(Debug)]
pub(super) struct UnifiedReport {
    pub scanned_files: usize,
    pub findings: Vec<UnifiedFinding>,
    pub coverage_gaps: Vec<AssetCoverageGap>,
    pub duplicate_overview: Option<DuplicateOverview>,
}

#[derive(Debug)]
pub(super) struct RuleTally {
    pub rule: String,
    pub severity: Severity,
    pub count: usize,
    pub files: usize,
}

#[derive(Debug)]
pub(super) struct OmittedRule {
    pub count: usize,
    pub files: usize,
}

#[derive(Debug)]
pub(super) struct FilteredReport<'a> {
    pub report: &'a UnifiedReport,
    pub total_errors: usize,
    pub total_warnings: usize,
    pub matched_errors: usize,
    pub matched_warnings: usize,
    pub filtered_out: usize,
    pub findings: Vec<UnifiedFinding>,
    pub tallies: Vec<RuleTally>,
    pub omitted_total: usize,
    pub omitted_by_rule: BTreeMap<String, OmittedRule>,
}
