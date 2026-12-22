use super::eval::parse_number;
use crate::{
    features::configuration::helpers::accessibility::MIN_FONT_SIZE,
    shared::{
        helpers::issue,
        models::{Diagnostic, Source},
    },
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum SectionKind {
    Other,
    Node,
    LabelSettings,
    Theme,
}

pub(super) fn check_source(source: &Source, min_size: usize, diagnostics: &mut Vec<Diagnostic>) {
    let mut root_type = SectionKind::Other;
    let mut section = SectionKind::Other;
    for (index, raw_line) in source.text.lines().enumerate() {
        let line_no = index + 1;
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with(';') {
            continue;
        }
        if trimmed.starts_with('[') {
            if trimmed.starts_with("[gd_resource ") {
                root_type = section_from_type(trimmed);
                section = SectionKind::Other;
            } else if trimmed.starts_with("[node ") {
                section = SectionKind::Node;
            } else if trimmed.starts_with("[sub_resource ") {
                section = section_from_type(trimmed);
            } else if trimmed == "[resource]" {
                section = root_type;
            } else {
                section = SectionKind::Other;
            }
            continue;
        }
        check_bbcode_line(source, trimmed, line_no, min_size, diagnostics);
        let Some((key, value)) = trimmed.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        let relevant = (section == SectionKind::Node
            && key.starts_with("theme_override_font_sizes/"))
            || (section == SectionKind::LabelSettings && key == "font_size")
            || (section == SectionKind::Theme && key == "default_font_size");
        if !relevant {
            continue;
        }
        let Some(size) = parse_number(value) else {
            continue;
        };
        if size > 0.0 && size < min_size as f64 {
            diagnostics.push(issue(
                &source.path,
                line_no,
                1,
                MIN_FONT_SIZE,
                key,
                &format!("font size {}", format_size(size)),
                &format!("at least {min_size}px"),
            ));
        }
    }
}

pub(super) fn check_bbcode_line(
    source: &Source,
    text: &str,
    line_no: usize,
    min_size: usize,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let mut cursor = text;
    while let Some(pos) = cursor.find("[font_size=") {
        let rest = &cursor[pos + "[font_size=".len()..];
        let Some(end) = rest.find(']') else {
            break;
        };
        let raw_num = rest[..end].trim();
        if let Some(size) = parse_number(raw_num)
            && size > 0.0
            && size < min_size as f64
        {
            diagnostics.push(issue(
                &source.path,
                line_no,
                1,
                MIN_FONT_SIZE,
                "[font_size]",
                &format!("font size {}", format_size(size)),
                &format!("at least {min_size}px"),
            ));
        }
        cursor = &rest[end + 1..];
    }
}

pub(super) fn format_size(size: f64) -> String {
    if (size - size.round()).abs() < 1e-6 {
        format!("{}", size.round() as i64)
    } else {
        format!("{size:.1}")
    }
}

fn section_from_type(header: &str) -> SectionKind {
    if header.contains("type=\"LabelSettings\"") {
        SectionKind::LabelSettings
    } else if header.contains("type=\"Theme\"") {
        SectionKind::Theme
    } else {
        SectionKind::Other
    }
}
