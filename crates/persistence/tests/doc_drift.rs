//! Schema-version drift check between the documentation and the code.
//!
//! The schema version table in `docs/file-format.md` states the current
//! schema version. This test fails in CI when that number drifts from
//! `SCHEMA_VERSION` in `crates/persistence/src/lib.rs`. It reads only two
//! files and runs no database, so it stays cheap on every platform.

use std::path::PathBuf;

/// Repository root, derived from this crate's location.
fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repository root resolves")
}

/// The version number the document states after the anchor marker.
fn documented_schema_version(doc: &str) -> Option<String> {
    let marker = "<!-- schema-version-anchor -->";
    let position = doc.find(marker)?;
    let rest = &doc[position + marker.len()..];
    let prefix = "**Current schema version: ";
    let start = rest.find(prefix)? + prefix.len();
    let tail = &rest[start..];
    let end = tail.find('.')?;
    let value = tail[..end].trim();
    (!value.is_empty() && value.chars().all(|c| c.is_ascii_digit())).then(|| value.to_string())
}

#[test]
fn doc_schema_version_matches_code() {
    let doc_path = repo_root().join("docs/file-format.md");
    let doc = std::fs::read_to_string(&doc_path)
        .unwrap_or_else(|error| panic!("read {}: {error}", doc_path.display()));

    let Some(documented) = documented_schema_version(&doc) else {
        panic!("docs/file-format.md carries no schema version after the anchor");
    };

    let expected = cadence_persistence::SCHEMA_VERSION.to_string();
    assert_eq!(
        documented, expected,
        "docs/file-format.md states schema version {documented} but SCHEMA_VERSION is {expected}; update the schema version table in the document"
    );
}
