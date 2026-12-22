mod accessibility;
mod analyze_project;
pub(crate) mod bundles;
mod contracts;
mod dependencies;
mod dependency_graph;
pub(crate) mod document_content;
pub(crate) mod documents;
pub(crate) mod feature_contracts;
pub(crate) mod file_roles;
mod identifiers;
mod roles;
pub(crate) mod script_roles;
mod sources;
mod suppressions;
pub mod ui;
pub(crate) use analyze_project::analyze_parsed_corpus;
pub use analyze_project::{analyze_corpus, analyze_project};
pub(crate) use identifiers::audit_symbols;
pub(crate) use identifiers::reference_symbols;
pub use sources::corpus;
pub(crate) use sources::{
    PRUNED_NAMES, ScriptTrees, identity, parsed_corpus_cached, parsed_corpus_for,
};
