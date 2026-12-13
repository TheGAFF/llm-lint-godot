use crate::{
    features::configuration::rules::{self, RuleExample},
    shared::models::Outcome,
};
use serde_json::Value;

pub(in crate::app) fn run_rules(args: &[String]) -> Outcome<i32> {
    let (query, json) = parse_args(args, "Usage: rules [query] [--json]")?;
    let catalog = rules::catalog()?;
    let Some(query) = query else {
        print_list(catalog, json)?;
        return Ok(0);
    };
    if let Some(entry) = exact_or_unique_suffix(catalog, query) {
        print_card(entry, json)?;
        return Ok(0);
    }
    let matched: Vec<&Value> = catalog
        .iter()
        .filter(|entry| matches_query(entry, query))
        .collect();
    if matched.is_empty() {
        return Err(format!("No rules match {query:?}; run godot-llm-lint rules").into());
    }
    if matched.len() == 1 {
        print_card(matched[0], json)?;
        return Ok(0);
    }
    if json {
        println!("{}", serde_json::to_string_pretty(&matched)?);
    } else {
        for entry in matched {
            print_summary_row(entry);
        }
    }
    Ok(0)
}

pub(in crate::app) fn run_explain(args: &[String]) -> Outcome<i32> {
    let usage = "Usage: explain <rule> [--json]";
    let (query, json) = parse_args(args, usage)?;
    let Some(query) = query else {
        return Err(usage.into());
    };
    let catalog = rules::catalog()?;
    if let Some(entry) = exact_or_unique_suffix(catalog, query) {
        print_card(entry, json)?;
        return Ok(0);
    }
    let matched: Vec<&Value> = catalog
        .iter()
        .filter(|entry| matches_query(entry, query))
        .collect();
    match matched.as_slice() {
        [] => Err(format!("Unknown rule {query:?}; run godot-llm-lint rules").into()),
        [single] => {
            print_card(single, json)?;
            Ok(0)
        }
        many => {
            let ids: Vec<&str> = many
                .iter()
                .filter_map(|entry| entry["id"].as_str())
                .take(8)
                .collect();
            let suffix = if many.len() > 8 { ", ..." } else { "" };
            Err(format!(
                "Ambiguous rule {query:?}; matches: {}{suffix}",
                ids.join(", ")
            )
            .into())
        }
    }
}

fn parse_args<'a>(args: &'a [String], usage: &str) -> Outcome<(Option<&'a str>, bool)> {
    let mut json = false;
    let mut query = None;
    for arg in args {
        if arg == "--json" {
            if json {
                return Err("Repeated --json".into());
            }
            json = true;
        } else if arg.starts_with('-') || query.is_some() {
            return Err(usage.into());
        } else {
            query = Some(arg.as_str());
        }
    }
    Ok((query, json))
}

fn exact_or_unique_suffix<'a>(catalog: &'a [Value], query: &str) -> Option<&'a Value> {
    if let Some(exact) = catalog
        .iter()
        .find(|entry| entry["id"].as_str() == Some(query))
    {
        return Some(exact);
    }
    let suffix_matches: Vec<&Value> = catalog
        .iter()
        .filter(|entry| entry["id"].as_str().and_then(|id| id.rsplit('/').next()) == Some(query))
        .collect();
    if suffix_matches.len() == 1 {
        Some(suffix_matches[0])
    } else {
        None
    }
}

fn matches_query(entry: &Value, query: &str) -> bool {
    let Some(id) = entry["id"].as_str() else {
        return false;
    };
    rules::matches_filter(id, query) || id.contains(query)
}

fn print_list(catalog: &[Value], json: bool) -> Outcome<()> {
    if json {
        println!("{}", serde_json::to_string_pretty(&catalog)?);
    } else {
        for rule in catalog {
            print_summary_row(rule);
        }
    }
    Ok(())
}

fn print_summary_row(rule: &Value) {
    println!(
        "{} [{}]: {}",
        rule["id"].as_str().unwrap_or(""),
        rule["default"].as_str().unwrap_or(""),
        rule["description"].as_str().unwrap_or("")
    );
}

fn print_card(rule: &Value, json: bool) -> Outcome<()> {
    let id = rule["id"].as_str().unwrap_or("");
    let default = rule["default"].as_str().unwrap_or("error");
    let source = rule["source"].as_str().unwrap_or("custom");
    let description = rule["description"].as_str().unwrap_or("");
    let configurable = rule["configurable"] != false;
    let options: Vec<&str> = rule["options"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let suppression = rules::suppression_guidance(id, configurable);
    let example = rules::examples()?.get(id);
    if json {
        let mut card = serde_json::json!({
            "id": id,
            "description": description,
            "default": default,
            "source": source,
            "configurable": configurable,
            "options": options,
            "suppression": suppression,
        });
        if let Some(example) = example
            && let Some(map) = card.as_object_mut()
        {
            map.insert("example".into(), serde_json::to_value(example)?);
        }
        println!("{}", serde_json::to_string_pretty(&card)?);
        return Ok(());
    }
    let levels = if configurable {
        "off, warn, error"
    } else {
        "error (input integrity)"
    };
    println!("{id}");
    println!("Default: {default} | Source: {source} | Levels: {levels}");
    println!("Description: {description}");
    if !options.is_empty() {
        println!("Options: {}", options.join(", "));
    }
    println!("Suppression: {suppression}");
    if let Some(example) = example {
        print_example(example);
    }
    Ok(())
}

fn print_example(example: &RuleExample) {
    for (label, snippet) in [("Failing", &example.failing), ("Passing", &example.passing)] {
        println!("{label} ({}):", snippet.path);
        if snippet.code.is_empty() {
            println!("  <empty file>");
            continue;
        }
        for line in snippet.code.lines().take(12) {
            println!("  {line}");
        }
        let total = snippet.code.lines().count();
        if total > 12 {
            println!("  ... (+{} lines)", total - 12);
        }
    }
}
