mod details;
mod git;
mod markdown;
mod metadata;
mod records;
pub(super) mod references;
mod review;
mod sources;

use crate::{
    features::configuration::{models::Project, rules},
    shared::{
        helpers::issue,
        models::{Corpus, Diagnostic, Outcome, Source},
    },
};
pub(super) use details::DocChecks;
use details::PendingSources;
pub(crate) use git::GitBaseline;
use rayon::prelude::*;
pub(crate) use records::DIRECTORY as RECORD_DIRECTORY;
pub(crate) use review::review;
use sources::{Snapshot, SourceScope};
use std::collections::{BTreeMap, BTreeSet};

enum CurrentSources {
    Complete(Snapshot),
    Missing(SourceScope),
}

struct Context<'a> {
    project: &'a Project,
    corpus: &'a Corpus,
    hashes: BTreeMap<String, String>,
}

struct Document<'a> {
    source: &'a Source,
    role: &'static str,
    metadata: metadata::Metadata,
    markdown: markdown::Markdown,
}

impl<'a> Document<'a> {
    fn parse(source: &'a Source) -> Option<Self> {
        let role = role(&source.path)?;
        let metadata = metadata::Metadata::parse(&source.text);
        let markdown = markdown::Markdown::parse(&source.text, metadata.body_offset);
        Some(Self {
            source,
            role,
            metadata,
            markdown,
        })
    }

    fn living(&self) -> bool {
        !matches!(self.role, "decision" | "verification")
    }

    fn diagnostic(&self, line: usize, rule: &str, actual: &str, expected: &str) -> Diagnostic {
        issue(
            &self.source.path,
            line,
            1,
            &format!("architecture/document-{rule}"),
            "<document>",
            actual,
            expected,
        )
    }
}

pub(crate) fn key_files(source: &Source) -> Vec<markdown::Declaration> {
    Document::parse(source)
        .filter(Document::living)
        .map_or_else(Vec::new, |document| markdown::declarations(&document))
}

pub(crate) fn source_declaration_matches(pattern: &str, file: &str, document: &str) -> bool {
    file != document
        && sources::safe(pattern)
        && if sources::glob(pattern) {
            rules::matches(pattern, file)
        } else {
            pattern == file
        }
}

fn role(path: &str) -> Option<&'static str> {
    let roles = [
        "specification",
        "guide",
        "reference",
        "standard",
        "decision",
        "verification",
    ];
    let stem = path.rsplit('/').next()?.strip_suffix(".md")?;
    roles
        .iter()
        .copied()
        .find(|role| stem.ends_with(&format!("_{role}")))
        .or_else(|| {
            roles.iter().copied().find(|role| {
                let folder = if *role == "verification" {
                    "verification".into()
                } else {
                    format!("{role}s")
                };
                path.contains(&format!("/docs/{folder}/"))
            })
        })
}

struct PreparedDocument<'a> {
    document: Document<'a>,
    dependent: bool,
    scope: Option<SourceScope>,
    diagnostics: Vec<Diagnostic>,
}

pub(super) fn check<'a>(
    project: &'a Project,
    corpus: &'a Corpus,
    targets: &[String],
    diagnostics: &mut Vec<Diagnostic>,
) -> Outcome<DocChecks<'a>> {
    let targets: Vec<_> = targets
        .iter()
        .map(|target| (target.as_str(), project.root.join(target).is_dir()))
        .collect();
    let prepared: Vec<_> = corpus
        .documents
        .par_iter()
        .filter_map(|source| prepare_document(project, corpus, source, &targets))
        .collect();
    let unique_paths: Vec<&str> = prepared
        .iter()
        .filter_map(|item| item.scope.as_ref())
        .filter(|scope| scope.missing_lines.is_empty())
        .flat_map(|scope| scope.paths().iter().map(String::as_str))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let hashes: BTreeMap<String, String> = unique_paths
        .par_iter()
        .map(|path| {
            let bytes = std::fs::read(project.root.join(path))?;
            Ok(((*path).to_owned(), sources::hash_bytes(&bytes, path)))
        })
        .collect::<Outcome<_>>()?;
    let mut context = Context {
        project,
        corpus,
        hashes,
    };
    let mut dependents = BTreeSet::new();
    let mut pending = BTreeMap::new();
    for item in prepared {
        if item.dependent {
            dependents.insert(item.document.source.path.clone());
        }
        diagnostics.extend(item.diagnostics);
        let Some(scope) = item.scope else {
            continue;
        };
        let current = if scope.missing_lines.is_empty() {
            CurrentSources::Complete(
                scope.snapshot(|path| sources::content_hash(&mut context, path))?,
            )
        } else {
            CurrentSources::Missing(scope)
        };
        if let Some(change) = PendingSources::detect(&item.document, current, diagnostics) {
            pending.insert(item.document.source.path.clone(), change);
        }
    }
    Ok(DocChecks {
        context,
        dependents,
        pending,
    })
}

fn prepare_document<'a>(
    project: &Project,
    corpus: &Corpus,
    source: &'a Source,
    targets: &[(&str, bool)],
) -> Option<PreparedDocument<'a>> {
    let document = Document::parse(source)?;
    let declarations = markdown::declarations(&document);
    let dependent = document.living() && affected(&declarations, targets);
    let mut diagnostics = Vec::new();
    document.validate_metadata(false, &mut diagnostics);
    document.validate_markdown_structure(&mut diagnostics);
    size(project, &document, &mut diagnostics);
    let scope = sources::scope(&document, &declarations, &corpus.files, &mut diagnostics);
    Some(PreparedDocument {
        document,
        dependent,
        scope,
        diagnostics,
    })
}

fn affected(declarations: &[markdown::Declaration], targets: &[(&str, bool)]) -> bool {
    declarations.iter().any(|declaration| {
        targets
            .iter()
            .any(|(target, directory)| sources::affected(&declaration.path, target, *directory))
    })
}

fn validate(
    context: &mut Context<'_>,
    document: &Document<'_>,
    declarations: &[markdown::Declaration],
    reviewing: bool,
    diagnostics: &mut Vec<Diagnostic>,
) -> Outcome<Option<CurrentSources>> {
    document.validate_metadata(reviewing, diagnostics);
    document.validate_markdown_structure(diagnostics);
    size(context.project, document, diagnostics);
    let Some(scope) = sources::scope(document, declarations, &context.corpus.files, diagnostics)
    else {
        return Ok(None);
    };
    if scope.missing_lines.is_empty() {
        let snapshot = scope.snapshot(|path| sources::content_hash(context, path))?;
        Ok(Some(CurrentSources::Complete(snapshot)))
    } else {
        Ok(Some(CurrentSources::Missing(scope)))
    }
}

fn size(project: &Project, document: &Document<'_>, diagnostics: &mut Vec<Diagnostic>) {
    let rule = "architecture/document-size";
    let defaults = if document.living() {
        (150, 1500)
    } else {
        (100, 1000)
    };
    let limit = |key, default| {
        rules::threshold_for_path(
            &project.settings.rules,
            &project.settings.overrides,
            rule,
            key,
            &document.source.path,
            default,
        )
    };
    let max_lines = limit("max_lines", defaults.0);
    let max_words = limit("max_words", defaults.1);
    let lines = document.source.text[document.metadata.body_offset..]
        .lines()
        .count();
    let words = document.markdown.words;
    if lines > max_lines || words > max_words {
        diagnostics.push(document.diagnostic(document.metadata.body_line, "size",
            &format!("{lines} body lines / {words} words"),
            &format!("At most {max_lines} body lines / {max_words} words; remove repetition, split focused topics, and link canonical facts or evidence")));
    }
}
