use super::{Document, markdown, metadata, sources};
use crate::{
    features::{
        configuration::{
            helpers::inside,
            models::Project,
            rules::{glob_prefix, matches},
        },
        parsing::helpers::resource_paths::{normalized, parent},
    },
    shared::{
        helpers::issue,
        models::{Corpus, Diagnostic, Outcome},
    },
};
use pulldown_cmark::{Event, LinkType, Options, Parser, Tag, TagEnd};
use rayon::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
struct References {
    targets: BTreeSet<(usize, String, bool)>,
    anchors: BTreeSet<String>,
}

pub(in crate::features::architecture::helpers) fn check(
    project: &Project,
    corpus: &Corpus,
    unused: &BTreeSet<String>,
    targets: &[String],
    deleted_paths: &BTreeSet<String>,
    dependents: &mut BTreeSet<String>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Outcome<Vec<(String, String)>> {
    let mut documents: BTreeMap<String, References> = corpus
        .documents
        .par_iter()
        .map(|source| {
            let mut refs = parse(&source.text, corpus);
            if let Some(document) = Document::parse(source) {
                refs.key_files(&document, corpus, unused);
            }
            (source.path.clone(), refs)
        })
        .collect();
    for root in ["README.md", "AGENTS.md"]
        .into_iter()
        .map(str::to_owned)
        .chain(
            project
                .settings
                .tooling_roots
                .iter()
                .map(|root| format!("{root}/README.md")),
        )
    {
        if corpus.paths.contains(&root) {
            let text = std::fs::read_to_string(project.root.join(&root))?;
            documents.insert(root, parse(&text, corpus));
        }
    }
    let index = TargetIndex {
        project,
        corpus,
        unused,
        documents,
        checkout: checkout_paths(project)?,
    };
    let mut broken_targets = Vec::new();
    for (doc, refs) in &index.documents {
        for (line, written, literal) in &refs.targets {
            let Some((path, fragment)) = local_target(doc, written, *literal) else {
                continue;
            };
            let Some(reason) = index.problem(&path, &fragment)? else {
                continue;
            };
            let lower = path.to_ascii_lowercase();
            broken_targets.push((doc.clone(), lower.clone()));
            if targets
                .iter()
                .any(|target| inside(&lower, &target.to_ascii_lowercase()))
                || deleted_paths
                    .iter()
                    .any(|deleted| lower == deleted.to_ascii_lowercase())
            {
                dependents.insert(doc.clone());
            }
            diagnostics.push(issue(doc, *line, 1, "architecture/document-reference", written, reason,
                "Use an existing, exactly cased project reference or describe historical evidence in prose"));
        }
    }
    Ok(broken_targets)
}

struct TargetIndex<'a> {
    project: &'a Project,
    corpus: &'a Corpus,
    unused: &'a BTreeSet<String>,
    documents: BTreeMap<String, References>,
    checkout: Option<BTreeSet<String>>,
}

impl TargetIndex<'_> {
    fn problem(&self, path: &str, fragment: &str) -> Outcome<Option<&'static str>> {
        let exists = match &self.checkout {
            Some(files) => {
                files.contains(path)
                    && (self.corpus.paths.contains(path) || self.project.root.join(path).exists())
            }
            None => self.corpus.paths.contains(path),
        };
        if !exists && !path.is_empty() {
            return Ok(Some(
                "Target is missing, unavailable on a clean checkout, or has different casing",
            ));
        }
        if self.unused.contains(path) {
            return Ok(Some("Target asset has no reachable Godot consumer"));
        }
        if fragment.is_empty() || !path.ends_with(".md") {
            return Ok(None);
        }
        let found = if let Some(document) = self.documents.get(path) {
            document.anchors.contains(fragment)
        } else {
            let target = self.project.root.join(path);
            target.is_file()
                && target
                    .canonicalize()?
                    .starts_with(self.project.root.canonicalize()?)
                && parse(&std::fs::read_to_string(target)?, self.corpus)
                    .anchors
                    .contains(fragment)
        };
        Ok((!found).then_some("Target Markdown heading does not exist"))
    }
}

impl References {
    fn key_files(&mut self, document: &Document<'_>, corpus: &Corpus, unused: &BTreeSet<String>) {
        for entry in markdown::declarations(document) {
            self.targets
                .retain(|(line, value, _)| *line != entry.line || value != &entry.path);
            if !sources::glob(&entry.path)
                && document.living()
                && !corpus.paths.contains(&entry.path)
            {
                // Missing living declarations already receive a document-sources finding.
                continue;
            }
            if !sources::glob(&entry.path) {
                self.targets.insert((entry.line, entry.path, true));
                continue;
            }
            let prefix = glob_prefix(&entry.path);
            let mut paths = corpus
                .files
                .range(prefix.to_owned()..)
                .take_while(|path| path.starts_with(prefix))
                .filter(|path| matches(&entry.path, path))
                .peekable();
            if paths.peek().is_none() && !document.living() {
                self.targets.insert((entry.line, entry.path.clone(), true));
            }
            self.targets.extend(
                paths
                    .filter(|path| unused.contains(*path))
                    .map(|path| (entry.line, path.clone(), true)),
            );
        }
    }

    fn heading(&mut self, title: &str) {
        let slug: String = title
            .to_lowercase()
            .chars()
            .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '_' | '-'))
            .map(|c| if c == ' ' { '-' } else { c })
            .collect();
        if self.anchors.insert(slug.clone()) {
            return;
        }
        for n in 1.. {
            if self.anchors.insert(format!("{slug}-{n}")) {
                break;
            }
        }
    }

    fn prose(&mut self, value: &str, line: usize, corpus: &Corpus) {
        for (offset, row) in value.lines().enumerate() {
            let words = row.split_whitespace().map(|w| {
                w.trim_start_matches(['(', '[', '"', '\x27'])
                    .trim_end_matches([')', ']', ',', '.', ':', ';', '"', '\x27'])
            });
            self.targets.extend(
                words
                    .filter(|word| literal_path(word, corpus))
                    .map(|word| (line + offset, word.to_owned(), true)),
            );
        }
    }
}

fn checkout_paths(project: &Project) -> Outcome<Option<BTreeSet<String>>> {
    if !project.root.join(".git").exists() {
        return Ok(None);
    }
    let bytes = super::git::output(
        &project.root,
        &[
            "-c",
            "core.fsmonitor=false",
            "ls-files",
            "--cached",
            "-z",
            "--",
            ".",
        ],
    )?;
    let mut paths = BTreeSet::new();
    for file in bytes
        .split(|&byte| byte == 0)
        .filter_map(|file| std::str::from_utf8(file).ok())
    {
        let mut path = file;
        while !path.is_empty() && paths.insert(path.to_owned()) {
            path = parent(path);
        }
    }
    Ok(Some(paths))
}

fn local_target(doc: &str, written: &str, literal: bool) -> Option<(String, String)> {
    let (raw, fragment) = written.split_once('#').unwrap_or((written, ""));
    let raw = if literal {
        raw.split("::").next().unwrap_or(raw)
    } else {
        raw.split('?').next().unwrap_or(raw)
    };
    let is_resource = raw.starts_with("res://");
    if !is_resource
        && (raw.starts_with("//")
            || raw
                .split_once(':')
                .is_some_and(|(scheme, _)| !scheme.contains('/')))
    {
        return None;
    }
    let raw = decode(raw.strip_prefix("res://").unwrap_or(raw));
    let rooted = literal || is_resource || raw.starts_with('/');
    let path = if raw.is_empty() {
        doc.to_owned()
    } else {
        normalized(
            if rooted { "" } else { parent(doc) },
            raw.trim_start_matches('/'),
        )
        .unwrap_or_else(|| written.to_owned())
    };
    Some((path, decode(fragment)))
}

fn decode(value: &str) -> String {
    let mut input = value.as_bytes();
    let mut result = Vec::with_capacity(input.len());
    while let Some((&byte, rest)) = input.split_first() {
        if byte == b'%'
            && rest.len() >= 2
            && let Ok(digits) = std::str::from_utf8(&rest[..2])
            && let Ok(value) = u8::from_str_radix(digits, 16)
        {
            result.push(value);
            input = &rest[2..];
            continue;
        }
        result.push(byte);
        input = rest;
    }
    String::from_utf8_lossy(&result).into_owned()
}

fn parse(text: &str, corpus: &Corpus) -> References {
    let body = &text[metadata::Metadata::parse(text).body_offset..];
    let offset = text.len() - body.len();
    let lines: Vec<_> = text.match_indices('\n').map(|(i, _)| i).collect();
    let line = |pos: usize| 1 + lines.partition_point(|&i| i < offset + pos);
    let parser = Parser::new_ext(body, Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS);
    let mut result = References::default();
    for (_, def) in parser.reference_definitions().iter() {
        result
            .targets
            .insert((line(def.span.start), def.dest.to_string(), false));
    }
    let mut code = false;
    let mut link_depth = 0usize;
    let mut heading = None::<String>;
    for (event, range) in parser.into_offset_iter() {
        match event {
            Event::Start(Tag::Heading { .. }) => heading = Some(String::new()),
            Event::End(TagEnd::Heading(_)) => {
                if let Some(title) = heading.take() {
                    result.heading(&title);
                }
            }
            Event::Start(Tag::CodeBlock(_)) => code = true,
            Event::End(TagEnd::CodeBlock) => code = false,
            Event::Start(
                Tag::Link {
                    dest_url,
                    link_type,
                    ..
                }
                | Tag::Image {
                    dest_url,
                    link_type,
                    ..
                },
            ) => {
                link_depth += 1;
                if !matches!(link_type, LinkType::Inline | LinkType::Autolink) {
                    continue;
                }
                result
                    .targets
                    .insert((line(range.start), dest_url.to_string(), false));
            }
            Event::End(TagEnd::Link | TagEnd::Image) => link_depth = link_depth.saturating_sub(1),
            Event::Code(value) => {
                if let Some(title) = &mut heading {
                    title.push_str(&value);
                }
                if !code && link_depth == 0 && literal_path(&value, corpus) {
                    result
                        .targets
                        .insert((line(range.start), value.to_string(), true));
                }
            }
            Event::Text(value) => {
                if !code && link_depth == 0 {
                    result.prose(&value, line(range.start), corpus);
                }
                if let Some(title) = &mut heading {
                    title.push_str(&value);
                }
            }
            _ => (),
        }
    }
    result
}

fn literal_path(value: &str, corpus: &Corpus) -> bool {
    let Some((root, tail)) = value.split_once('/') else {
        return false;
    };
    !tail.is_empty()
        && !value.contains(char::is_whitespace)
        && !value.contains(['*', '?', '<', '>', '{', '}', '|', '"', '\x27'])
        && !value.contains("...")
        && !value.ends_with('/')
        && (root == "res:"
            || corpus.paths.contains(root)
            || matches!(
                root.to_ascii_lowercase().as_str(),
                "src" | "tools" | "docs" | "addons"
            ))
        && std::path::Path::new(tail).extension().is_some()
}
